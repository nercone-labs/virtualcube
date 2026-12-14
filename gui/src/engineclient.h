// The window's connection to the engine: started when needed, reconnected when lost, and
// callable from QML.
#pragma once

#include "engineconnection.h"

#include <QJSValue>
#include <QObject>
#include <QQmlEngine>
#include <QTimer>
#include <QVariantMap>

class EngineClient : public QObject
{
    Q_OBJECT
    QML_ELEMENT
    QML_SINGLETON
    Q_PROPERTY(bool connected READ connected NOTIFY connectedChanged)
    Q_PROPERTY(QString status READ status NOTIFY statusChanged)
    Q_PROPERTY(QVariantMap info READ info NOTIFY connectedChanged)
    Q_PROPERTY(QString socketPath READ socketPath CONSTANT)

public:
    static EngineClient *instance();
    static EngineClient *create(QQmlEngine *, QJSEngine *);

    bool connected() const;
    QString status() const;
    QVariantMap info() const;
    QString socketPath() const;

    // Calls a method of the engine; `callback(result, error)` runs when it answers, with
    // `error` null on success or {code, message}.
    Q_INVOKABLE void call(const QString &method, const QVariant &params = {}, const QJSValue &callback = {});
    // The same, for C++.
    void call(const QString &method, const QJsonObject &params, EngineConnection::Callback callback);

    // Turns a file:// URL (from a file dialog) into a path.
    Q_INVOKABLE QString toLocalFile(const QVariant &url) const;
    // Copies text to the host's clipboard.
    Q_INVOKABLE void copyText(const QString &text) const;

    void start();

Q_SIGNALS:
    void connectedChanged();
    void statusChanged();
    // The engine answered its greeting and sends events: load everything.
    void ready();
    void eventReceived(const QVariantMap &event);

private:
    explicit EngineClient(QObject *parent = nullptr);
    void tryConnect();
    void onFailed(const QString &reason, bool notRunning);
    bool spawnEngine();
    void setStatus(const QString &status);

    EngineConnection m_connection;
    QTimer m_retry;
    QString m_status;
    QVariantMap m_info;
    bool m_ready = false;
    qint64 m_spawnedAt = 0;
    int m_attempts = 0;
};
