// A connection to VirtualCUBE's engine: JSON messages, one a line, over its Unix socket.
#pragma once

#include <QHash>
#include <QJsonObject>
#include <QJsonValue>
#include <QLocalSocket>
#include <QObject>
#include <functional>

class EngineConnection : public QObject
{
    Q_OBJECT
public:
    using Callback = std::function<void(const QJsonValue &result, const QJsonObject &error)>;

    explicit EngineConnection(QObject *parent = nullptr);
    ~EngineConnection() override;

    void connectTo(const QString &path);
    void close();
    bool isConnected() const;

    // Calls `method`; `callback` gets the result, or an error object ({code, message}).
    void call(const QString &method, const QJsonObject &params, Callback callback = {});
    // Sends a notification, which gets no answer.
    void notify(const QString &method, const QJsonObject &params);

Q_SIGNALS:
    void connected();
    void disconnected();
    void failed(const QString &reason, bool notRunning);
    void event(const QJsonObject &event);

private:
    void onReadyRead();
    void failPending(const QString &message);
    void send(const QJsonObject &message);

    QLocalSocket m_socket;
    QByteArray m_buffer;
    quint64 m_nextId = 1;
    QHash<quint64, Callback> m_pending;
};
