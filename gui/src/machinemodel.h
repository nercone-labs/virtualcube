// The library of machines, kept in step with the engine's events.
#pragma once

#include <QAbstractListModel>
#include <QHash>
#include <QQmlEngine>
#include <QVariantMap>

class MachineModel : public QAbstractListModel
{
    Q_OBJECT
    QML_ELEMENT
    QML_SINGLETON
    Q_PROPERTY(int count READ count NOTIFY countChanged)
    Q_PROPERTY(int runningCount READ runningCount NOTIFY runningCountChanged)
    Q_PROPERTY(bool loaded READ loaded NOTIFY loadedChanged)

public:
    enum Role {
        IdRole = Qt::UserRole + 1,
        NameRole,
        OsRole,
        DescriptionRole,
        StateRole,
        VcpusRole,
        MemoryMibRole,
        AutostartRole,
        HasDisplayRole,
        StartedAtRole,
        CpuRole,
        MemoryUsedRole,
        DiskReadRole,
        DiskWriteRole,
        GuestRole,
        NoticesRole,
        LastErrorRole,
        ConfigErrorRole,
        CpuHistoryRole,
        SummaryRole,
    };

    static MachineModel *instance();
    static MachineModel *create(QQmlEngine *, QJSEngine *);

    int rowCount(const QModelIndex &parent = {}) const override;
    QVariant data(const QModelIndex &index, int role) const override;
    QHash<int, QByteArray> roleNames() const override;

    int count() const;
    int runningCount() const;
    bool loaded() const;

    Q_INVOKABLE QVariantMap get(const QString &id) const;
    Q_INVOKABLE int indexOf(const QString &id) const;
    Q_INVOKABLE QVariantList cpuHistory(const QString &id) const;
    // A machine by name, ID or the start of either (for --machine).
    Q_INVOKABLE QString find(const QString &key) const;
    Q_INVOKABLE void reload();

Q_SIGNALS:
    void countChanged();
    void runningCountChanged();
    void loadedChanged();
    // A machine's summary changed (state, guest, notices…).
    void machineChanged(const QString &id);
    void notice(const QString &id, const QString &level, const QString &text);
    void progress(const QString &task, const QString &text, bool done);
    void hostChanged();

private:
    explicit MachineModel(QObject *parent = nullptr);
    void onEvent(const QVariantMap &event);
    void upsert(const QVariantMap &summary);
    void remove(const QString &id);
    void sort();
    void onHostClipboard();

    QList<QVariantMap> m_machines;
    QHash<QString, QList<double>> m_cpu;
    bool m_loaded = false;
    QString m_lastClipboard;
};
