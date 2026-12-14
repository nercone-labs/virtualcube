#include "machinemodel.h"
#include "engineclient.h"

#include <QClipboard>
#include <QGuiApplication>
#include <QJsonArray>
#include <QJsonObject>

static MachineModel *s_instance = nullptr;
static constexpr int HistoryLength = 60;

static bool isActive(const QString &state)
{
    return state == QLatin1String("running") || state == QLatin1String("paused") || state == QLatin1String("stopping");
}

MachineModel *MachineModel::instance()
{
    if (!s_instance) {
        s_instance = new MachineModel(qApp);
    }
    return s_instance;
}

MachineModel *MachineModel::create(QQmlEngine *, QJSEngine *)
{
    auto *m = instance();
    QJSEngine::setObjectOwnership(m, QJSEngine::CppOwnership);
    return m;
}

MachineModel::MachineModel(QObject *parent)
    : QAbstractListModel(parent)
{
    auto *engine = EngineClient::instance();
    connect(engine, &EngineClient::ready, this, &MachineModel::reload);
    connect(engine, &EngineClient::eventReceived, this, &MachineModel::onEvent);
    connect(QGuiApplication::clipboard(), &QClipboard::dataChanged, this, &MachineModel::onHostClipboard);
}

void MachineModel::reload()
{
    EngineClient::instance()->call(QStringLiteral("vm.list"), QJsonObject{}, [this](const QJsonValue &result, const QJsonObject &error) {
        if (!error.isEmpty()) {
            return;
        }
        const int running = runningCount();
        beginResetModel();
        m_machines.clear();
        for (const auto &v : result.toArray()) {
            m_machines.append(v.toObject().toVariantMap());
        }
        std::sort(m_machines.begin(), m_machines.end(), [](const QVariantMap &a, const QVariantMap &b) {
            return a.value(QStringLiteral("name")).toString().localeAwareCompare(b.value(QStringLiteral("name")).toString()) < 0;
        });
        endResetModel();
        Q_EMIT countChanged();
        if (running != runningCount()) {
            Q_EMIT runningCountChanged();
        }
        if (!m_loaded) {
            m_loaded = true;
            Q_EMIT loadedChanged();
        }
    });
}

void MachineModel::onEvent(const QVariantMap &event)
{
    const QString type = event.value(QStringLiteral("type")).toString();
    if (type == QLatin1String("machine_added") || type == QLatin1String("machine_changed")) {
        upsert(event.value(QStringLiteral("machine")).toMap());
    } else if (type == QLatin1String("machine_removed")) {
        remove(event.value(QStringLiteral("id")).toString());
    } else if (type == QLatin1String("stats")) {
        const QString id = event.value(QStringLiteral("id")).toString();
        const int row = indexOf(id);
        if (row < 0) {
            return;
        }
        const QVariantMap usage = event.value(QStringLiteral("usage")).toMap();
        m_machines[row].insert(QStringLiteral("usage"), usage);
        auto &history = m_cpu[id];
        history.append(usage.value(QStringLiteral("cpu")).toDouble());
        while (history.size() > HistoryLength) {
            history.removeFirst();
        }
        Q_EMIT dataChanged(index(row), index(row), {CpuRole, MemoryUsedRole, DiskReadRole, DiskWriteRole, CpuHistoryRole});
    } else if (type == QLatin1String("notice")) {
        Q_EMIT notice(event.value(QStringLiteral("id")).toString(), event.value(QStringLiteral("level")).toString(), event.value(QStringLiteral("text")).toString());
    } else if (type == QLatin1String("clipboard")) {
        const QString text = event.value(QStringLiteral("text")).toString();
        if (text != m_lastClipboard) {
            m_lastClipboard = text;
            QGuiApplication::clipboard()->setText(text);
        }
    } else if (type == QLatin1String("progress")) {
        Q_EMIT progress(event.value(QStringLiteral("task")).toString(), event.value(QStringLiteral("text")).toString(), event.value(QStringLiteral("done")).toBool());
    } else if (type == QLatin1String("host_changed")) {
        Q_EMIT hostChanged();
    }
}

void MachineModel::onHostClipboard()
{
    const QString text = QGuiApplication::clipboard()->text();
    if (text.isEmpty() || text == m_lastClipboard) {
        return;
    }
    m_lastClipboard = text;
    // Every running machine whose agent shares the clipboard gets it.
    for (const auto &m : std::as_const(m_machines)) {
        const QVariantMap guest = m.value(QStringLiteral("guest")).toMap();
        if (isActive(m.value(QStringLiteral("state")).toString()) && guest.value(QStringLiteral("features")).toStringList().contains(QStringLiteral("clipboard"))) {
            EngineClient::instance()->call(QStringLiteral("vm.clipboard"),
                                           QJsonObject{{QStringLiteral("id"), m.value(QStringLiteral("id")).toString()}, {QStringLiteral("text"), text}},
                                           [](const QJsonValue &, const QJsonObject &) { });
        }
    }
}

void MachineModel::upsert(const QVariantMap &summary)
{
    const QString id = summary.value(QStringLiteral("id")).toString();
    const int running = runningCount();
    const int row = indexOf(id);
    if (row >= 0) {
        // Usage comes with stats events; a change event's figures are as fresh.
        m_machines[row] = summary;
        if (!isActive(summary.value(QStringLiteral("state")).toString())) {
            m_cpu.remove(id);
        }
        Q_EMIT dataChanged(index(row), index(row));
        // A rename may move it.
        sort();
    } else {
        const QString name = summary.value(QStringLiteral("name")).toString();
        int at = 0;
        while (at < m_machines.size() && m_machines[at].value(QStringLiteral("name")).toString().localeAwareCompare(name) < 0) {
            at++;
        }
        beginInsertRows({}, at, at);
        m_machines.insert(at, summary);
        endInsertRows();
        Q_EMIT countChanged();
    }
    if (running != runningCount()) {
        Q_EMIT runningCountChanged();
    }
    Q_EMIT machineChanged(id);
}

void MachineModel::sort()
{
    for (int i = 0; i + 1 < m_machines.size(); i++) {
        const QString a = m_machines[i].value(QStringLiteral("name")).toString();
        const QString b = m_machines[i + 1].value(QStringLiteral("name")).toString();
        if (a.localeAwareCompare(b) > 0) {
            // Rare (a rename): reset rather than work out the move.
            beginResetModel();
            std::sort(m_machines.begin(), m_machines.end(), [](const QVariantMap &x, const QVariantMap &y) {
                return x.value(QStringLiteral("name")).toString().localeAwareCompare(y.value(QStringLiteral("name")).toString()) < 0;
            });
            endResetModel();
            return;
        }
    }
}

void MachineModel::remove(const QString &id)
{
    const int row = indexOf(id);
    if (row < 0) {
        return;
    }
    const int running = runningCount();
    beginRemoveRows({}, row, row);
    m_machines.removeAt(row);
    endRemoveRows();
    m_cpu.remove(id);
    Q_EMIT countChanged();
    if (running != runningCount()) {
        Q_EMIT runningCountChanged();
    }
    Q_EMIT machineChanged(id);
}

int MachineModel::rowCount(const QModelIndex &parent) const
{
    return parent.isValid() ? 0 : int(m_machines.size());
}

QVariant MachineModel::data(const QModelIndex &index, int role) const
{
    if (!index.isValid() || index.row() >= m_machines.size()) {
        return {};
    }
    const QVariantMap &m = m_machines.at(index.row());
    const QVariantMap usage = m.value(QStringLiteral("usage")).toMap();
    switch (role) {
    case IdRole:
        return m.value(QStringLiteral("id"));
    case NameRole:
    case Qt::DisplayRole:
        return m.value(QStringLiteral("name"));
    case OsRole:
        return m.value(QStringLiteral("os"));
    case DescriptionRole:
        return m.value(QStringLiteral("description"));
    case StateRole:
        return m.value(QStringLiteral("state"));
    case VcpusRole:
        return m.value(QStringLiteral("vcpus"));
    case MemoryMibRole:
        return m.value(QStringLiteral("memory_mib"));
    case AutostartRole:
        return m.value(QStringLiteral("autostart"));
    case HasDisplayRole:
        return m.value(QStringLiteral("has_display"));
    case StartedAtRole:
        return m.value(QStringLiteral("started_at"));
    case CpuRole:
        return usage.value(QStringLiteral("cpu"));
    case MemoryUsedRole:
        return usage.value(QStringLiteral("memory"));
    case DiskReadRole:
        return usage.value(QStringLiteral("disk_read"));
    case DiskWriteRole:
        return usage.value(QStringLiteral("disk_write"));
    case GuestRole:
        return m.value(QStringLiteral("guest"));
    case NoticesRole:
        return m.value(QStringLiteral("notices"));
    case LastErrorRole:
        return m.value(QStringLiteral("last_error"));
    case ConfigErrorRole:
        return m.value(QStringLiteral("config_error"));
    case CpuHistoryRole:
        return cpuHistory(m.value(QStringLiteral("id")).toString());
    case SummaryRole:
        return m;
    }
    return {};
}

QHash<int, QByteArray> MachineModel::roleNames() const
{
    return {
        {IdRole, "machineId"},
        {NameRole, "name"},
        {OsRole, "os"},
        {DescriptionRole, "description"},
        {StateRole, "state"},
        {VcpusRole, "vcpus"},
        {MemoryMibRole, "memoryMib"},
        {AutostartRole, "autostart"},
        {HasDisplayRole, "hasDisplay"},
        {StartedAtRole, "startedAt"},
        {CpuRole, "cpu"},
        {MemoryUsedRole, "memoryUsed"},
        {DiskReadRole, "diskRead"},
        {DiskWriteRole, "diskWrite"},
        {GuestRole, "guest"},
        {NoticesRole, "notices"},
        {LastErrorRole, "lastError"},
        {ConfigErrorRole, "configError"},
        {CpuHistoryRole, "cpuHistory"},
        {SummaryRole, "summary"},
    };
}

int MachineModel::count() const
{
    return int(m_machines.size());
}

int MachineModel::runningCount() const
{
    return int(std::count_if(m_machines.begin(), m_machines.end(), [](const QVariantMap &m) { return isActive(m.value(QStringLiteral("state")).toString()); }));
}

bool MachineModel::loaded() const
{
    return m_loaded;
}

QVariantMap MachineModel::get(const QString &id) const
{
    const int row = indexOf(id);
    return row < 0 ? QVariantMap() : m_machines.at(row);
}

int MachineModel::indexOf(const QString &id) const
{
    for (int i = 0; i < m_machines.size(); i++) {
        if (m_machines.at(i).value(QStringLiteral("id")).toString() == id) {
            return i;
        }
    }
    return -1;
}

QVariantList MachineModel::cpuHistory(const QString &id) const
{
    QVariantList out;
    for (double v : m_cpu.value(id)) {
        out.append(v);
    }
    return out;
}

QString MachineModel::find(const QString &key) const
{
    const QString lower = key.trimmed().toLower();
    QStringList prefix;
    for (const auto &m : m_machines) {
        const QString id = m.value(QStringLiteral("id")).toString();
        const QString name = m.value(QStringLiteral("name")).toString();
        if (id == lower || name.toLower() == lower) {
            return id;
        }
        if (id.startsWith(lower) || name.toLower().startsWith(lower)) {
            prefix.append(id);
        }
    }
    return prefix.size() == 1 ? prefix.first() : QString();
}
