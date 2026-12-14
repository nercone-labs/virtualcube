#include "engineconnection.h"

#include <QJsonDocument>

EngineConnection::EngineConnection(QObject *parent)
    : QObject(parent)
{
    connect(&m_socket, &QLocalSocket::connected, this, &EngineConnection::connected);
    connect(&m_socket, &QLocalSocket::readyRead, this, &EngineConnection::onReadyRead);
    connect(&m_socket, &QLocalSocket::disconnected, this, [this] {
        failPending(tr("The connection to the engine was lost."));
        Q_EMIT disconnected();
    });
    connect(&m_socket, &QLocalSocket::errorOccurred, this, [this](QLocalSocket::LocalSocketError error) {
        const bool notRunning = error == QLocalSocket::ServerNotFoundError || error == QLocalSocket::ConnectionRefusedError;
        if (m_socket.state() != QLocalSocket::ConnectedState) {
            failPending(m_socket.errorString());
            Q_EMIT failed(m_socket.errorString(), notRunning);
        }
    });
}

EngineConnection::~EngineConnection()
{
    m_socket.disconnect(this);
    m_socket.abort();
}

void EngineConnection::connectTo(const QString &path)
{
    m_socket.abort();
    m_buffer.clear();
    m_socket.connectToServer(path);
}

void EngineConnection::close()
{
    m_socket.abort();
}

bool EngineConnection::isConnected() const
{
    return m_socket.state() == QLocalSocket::ConnectedState;
}

void EngineConnection::send(const QJsonObject &message)
{
    QByteArray line = QJsonDocument(message).toJson(QJsonDocument::Compact);
    line.append('\n');
    m_socket.write(line);
}

void EngineConnection::call(const QString &method, const QJsonObject &params, Callback callback)
{
    if (!isConnected()) {
        if (callback) {
            callback(QJsonValue(), QJsonObject{{QStringLiteral("code"), QStringLiteral("disconnected")},
                                               {QStringLiteral("message"), tr("The engine is not connected.")}});
        }
        return;
    }
    const quint64 id = m_nextId++;
    if (callback) {
        m_pending.insert(id, std::move(callback));
    } else {
        // Answers nobody waits for are still read and dropped.
        m_pending.insert(id, {});
    }
    send(QJsonObject{{QStringLiteral("id"), double(id)}, {QStringLiteral("method"), method}, {QStringLiteral("params"), params}});
}

void EngineConnection::notify(const QString &method, const QJsonObject &params)
{
    if (isConnected()) {
        send(QJsonObject{{QStringLiteral("method"), method}, {QStringLiteral("params"), params}});
    }
}

void EngineConnection::onReadyRead()
{
    m_buffer.append(m_socket.readAll());
    qsizetype start = 0;
    while (true) {
        const qsizetype end = m_buffer.indexOf('\n', start);
        if (end < 0) {
            break;
        }
        const QByteArray line = m_buffer.mid(start, end - start);
        start = end + 1;
        QJsonParseError error;
        const QJsonDocument doc = QJsonDocument::fromJson(line, &error);
        if (!doc.isObject()) {
            continue;
        }
        const QJsonObject message = doc.object();
        if (message.contains(QStringLiteral("event"))) {
            Q_EMIT event(message.value(QStringLiteral("event")).toObject());
            continue;
        }
        const quint64 id = quint64(message.value(QStringLiteral("id")).toDouble());
        const auto it = m_pending.find(id);
        if (it == m_pending.end()) {
            continue;
        }
        const Callback callback = it.value();
        m_pending.erase(it);
        if (callback) {
            callback(message.value(QStringLiteral("result")), message.value(QStringLiteral("error")).toObject());
        }
    }
    m_buffer.remove(0, start);
}

void EngineConnection::failPending(const QString &message)
{
    const auto pending = std::exchange(m_pending, {});
    const QJsonObject error{{QStringLiteral("code"), QStringLiteral("disconnected")}, {QStringLiteral("message"), message}};
    for (const auto &callback : pending) {
        if (callback) {
            callback(QJsonValue(), error);
        }
    }
}
