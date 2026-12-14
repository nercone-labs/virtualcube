#include "engineclient.h"
#include "paths.h"

#include <QClipboard>
#include <QDateTime>
#include <QGuiApplication>
#include <QJsonArray>
#include <QJsonDocument>
#include <QProcess>
#include <QUrl>

static EngineClient *s_instance = nullptr;

EngineClient *EngineClient::instance()
{
    if (!s_instance) {
        s_instance = new EngineClient(qApp);
    }
    return s_instance;
}

EngineClient *EngineClient::create(QQmlEngine *, QJSEngine *)
{
    auto *e = instance();
    QJSEngine::setObjectOwnership(e, QJSEngine::CppOwnership);
    return e;
}

EngineClient::EngineClient(QObject *parent)
    : QObject(parent)
{
    m_retry.setSingleShot(true);
    connect(&m_retry, &QTimer::timeout, this, &EngineClient::tryConnect);
    connect(&m_connection, &EngineConnection::failed, this, &EngineClient::onFailed);
    connect(&m_connection, &EngineConnection::connected, this, [this] {
        m_attempts = 0;
        const QJsonObject hello{{QStringLiteral("client"), QStringLiteral("virtualcube")}, {QStringLiteral("protocol"), 1}};
        m_connection.call(QStringLiteral("engine.hello"), hello, [this](const QJsonValue &result, const QJsonObject &error) {
            if (!error.isEmpty()) {
                setStatus(error.value(QStringLiteral("message")).toString());
                return;
            }
            m_info = result.toObject().toVariantMap();
            m_connection.call(QStringLiteral("events.subscribe"), {}, [this](const QJsonValue &, const QJsonObject &) {
                m_ready = true;
                setStatus(QString());
                Q_EMIT connectedChanged();
                Q_EMIT ready();
            });
        });
    });
    connect(&m_connection, &EngineConnection::disconnected, this, [this] {
        m_ready = false;
        Q_EMIT connectedChanged();
        setStatus(tr("Reconnecting to the engine…"));
        m_retry.start(300);
    });
    connect(&m_connection, &EngineConnection::event, this, [this](const QJsonObject &event) {
        Q_EMIT eventReceived(event.toVariantMap());
    });
}

void EngineClient::start()
{
    setStatus(tr("Connecting to the engine…"));
    tryConnect();
}

void EngineClient::tryConnect()
{
    m_connection.connectTo(Paths::socketPath());
}

void EngineClient::onFailed(const QString &reason, bool notRunning)
{
    m_attempts++;
    const qint64 now = QDateTime::currentMSecsSinceEpoch();
    // Not running: start it, at most every 20 seconds (a previous engine may still be
    // shutting its machines down, and holds the place until then).
    if (notRunning && now - m_spawnedAt > 20000) {
        m_spawnedAt = now;
        if (!spawnEngine()) {
            setStatus(tr("The engine (vcubed) was not found. Is VirtualCUBE installed?"));
            m_retry.start(5000);
            return;
        }
        setStatus(tr("Starting the engine…"));
    } else if (m_attempts > 50) {
        setStatus(tr("Cannot reach the engine: %1").arg(reason));
    }
    m_retry.start(m_attempts < 20 ? 100 : 1000);
}

bool EngineClient::spawnEngine()
{
    const QString program = Paths::engineBinary();
    if (program.isEmpty()) {
        return false;
    }
    // setsid: the engine and its machines outlive the window and its terminal.
    QProcess p;
    p.setProgram(program);
    p.setArguments({QStringLiteral("--idle-exit")});
    p.setStandardInputFile(QProcess::nullDevice());
    p.setStandardOutputFile(QProcess::nullDevice());
    p.setStandardErrorFile(QProcess::nullDevice());
    return p.startDetached();
}

void EngineClient::setStatus(const QString &status)
{
    if (status != m_status) {
        m_status = status;
        Q_EMIT statusChanged();
    }
}

bool EngineClient::connected() const
{
    return m_ready && m_connection.isConnected();
}

QString EngineClient::status() const
{
    return m_status;
}

QVariantMap EngineClient::info() const
{
    return m_info;
}

QString EngineClient::socketPath() const
{
    return Paths::socketPath();
}

void EngineClient::call(const QString &method, const QJsonObject &params, EngineConnection::Callback callback)
{
    m_connection.call(method, params, std::move(callback));
}

void EngineClient::call(const QString &method, const QVariant &params, const QJSValue &callback)
{
    QJsonObject p;
    if (params.isValid() && !params.isNull()) {
        p = QJsonValue::fromVariant(params.canConvert<QJSValue>() ? params.value<QJSValue>().toVariant() : params).toObject();
    }
    QJSValue cb = callback;
    m_connection.call(method, p, [this, cb](const QJsonValue &result, const QJsonObject &error) mutable {
        if (!cb.isCallable()) {
            return;
        }
        QJSEngine *engine = qjsEngine(this);
        if (!engine) {
            return;
        }
        const QJSValue r = engine->toScriptValue(result.toVariant());
        const QJSValue e = error.isEmpty() ? QJSValue(QJSValue::NullValue) : engine->toScriptValue(error.toVariantMap());
        cb.call({r, e});
    });
}

QString EngineClient::toLocalFile(const QVariant &url) const
{
    const QUrl u = url.toUrl();
    if (u.isLocalFile()) {
        return u.toLocalFile();
    }
    return url.toString();
}

void EngineClient::copyText(const QString &text) const
{
    QGuiApplication::clipboard()->setText(text);
}
