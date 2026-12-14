// A machine's screen: the picture the engine keeps in shared memory, drawn with Qt Quick,
// and the keyboard and pointer sent back to the guest.
#pragma once

#include "engineconnection.h"

#include <QElapsedTimer>
#include <QFile>
#include <QImage>
#include <QQuickItem>
#include <QTimer>

class DisplayItem : public QQuickItem
{
    Q_OBJECT
    QML_ELEMENT
    // The machine to show (its ID).
    Q_PROPERTY(QString machineId READ machineId WRITE setMachineId NOTIFY machineIdChanged)
    // Keyboard and pointer go to the guest.
    Q_PROPERTY(bool interactive READ interactive WRITE setInteractive NOTIFY interactiveChanged)
    // Fewer frames, for previews: at most `maxFps` a second.
    Q_PROPERTY(int maxFps READ maxFps WRITE setMaxFps NOTIFY maxFpsChanged)
    // fit: scaled to the item, keeping the aspect; actual: one guest pixel per device pixel
    // (centred); stretch: filling the item.
    Q_PROPERTY(QString scaleMode READ scaleMode WRITE setScaleMode NOTIFY scaleModeChanged)
    // Ask the guest for a screen the size of the item (through its agent, or QEMU).
    Q_PROPERTY(bool autoResize READ autoResize WRITE setAutoResize NOTIFY autoResizeChanged)
    Q_PROPERTY(int frameWidth READ frameWidth NOTIFY frameSizeChanged)
    Q_PROPERTY(int frameHeight READ frameHeight NOTIFY frameSizeChanged)
    Q_PROPERTY(bool ready READ ready NOTIFY readyChanged)
    // The picture is the guest agent's capture of a passed-through GPU.
    Q_PROPERTY(bool agentSource READ agentSource NOTIFY readyChanged)
    Q_PROPERTY(QString error READ error NOTIFY errorChanged)
    // Frames drawn per second, for the status bar.
    Q_PROPERTY(int fps READ fps NOTIFY fpsChanged)
    // The keyboard is the guest's (the item has focus).
    Q_PROPERTY(bool grabbed READ grabbed NOTIFY grabbedChanged)

public:
    explicit DisplayItem(QQuickItem *parent = nullptr);
    ~DisplayItem() override;

    QString machineId() const;
    void setMachineId(const QString &id);
    bool interactive() const;
    void setInteractive(bool on);
    int maxFps() const;
    void setMaxFps(int fps);
    QString scaleMode() const;
    void setScaleMode(const QString &mode);
    bool autoResize() const;
    void setAutoResize(bool on);
    int frameWidth() const;
    int frameHeight() const;
    bool ready() const;
    bool agentSource() const;
    QString error() const;
    int fps() const;
    bool grabbed() const;

    // Presses keys together (Linux key codes), then lets them go: Ctrl+Alt+Delete and such.
    Q_INVOKABLE void sendCombo(const QList<int> &codes);
    // Takes the keyboard back from the guest.
    Q_INVOKABLE void release();
    // Saves what is on the screen to a PNG; returns whether it worked.
    Q_INVOKABLE bool saveImage(const QString &path) const;

Q_SIGNALS:
    void machineIdChanged();
    void interactiveChanged();
    void maxFpsChanged();
    void scaleModeChanged();
    void autoResizeChanged();
    void frameSizeChanged();
    void readyChanged();
    void errorChanged();
    void fpsChanged();
    void grabbedChanged();
    // The user pressed the host key (Ctrl+Alt+G) to take the keyboard back.
    void hostKeyPressed();

protected:
    QSGNode *updatePaintNode(QSGNode *old, UpdatePaintNodeData *) override;
    void geometryChange(const QRectF &newGeometry, const QRectF &oldGeometry) override;
    bool event(QEvent *e) override;
    void keyPressEvent(QKeyEvent *e) override;
    void keyReleaseEvent(QKeyEvent *e) override;
    void mousePressEvent(QMouseEvent *e) override;
    void mouseReleaseEvent(QMouseEvent *e) override;
    void mouseMoveEvent(QMouseEvent *e) override;
    void hoverMoveEvent(QHoverEvent *e) override;
    void wheelEvent(QWheelEvent *e) override;
    void focusInEvent(QFocusEvent *e) override;
    void focusOutEvent(QFocusEvent *e) override;
    void itemChange(ItemChange change, const ItemChangeData &value) override;

private:
    void reconnect();
    void open();
    void waitFrame();
    void onFrame(const QJsonObject &frame);
    bool mapShm(const QString &path, int width, int height);
    void unmapShm();
    QRectF pictureRect() const;
    QPoint toGuest(QPointF pos, bool *inside = nullptr) const;
    void sendPointer(QPointF pos, Qt::MouseButtons buttons);
    void sendKey(QKeyEvent *e, bool down);
    void releaseKeys();
    void requestResize();
    void setError(const QString &error);

    QString m_machineId;
    bool m_interactive = true;
    int m_maxFps = 0;
    QString m_scaleMode = QStringLiteral("fit");
    bool m_autoResize = false;

    EngineConnection *m_conn = nullptr;
    QTimer m_reconnect;
    QTimer m_resizeTimer;
    QTimer m_throttle;
    QElapsedTimer m_lastFrame;
    bool m_waiting = false;
    quint64 m_seq = 0;

    QFile m_shmFile;
    uchar *m_shm = nullptr;
    qint64 m_shmSize = 0;
    QString m_shmPath;
    int m_width = 0;
    int m_height = 0;
    int m_stride = 0;
    bool m_ready = false;
    bool m_agent = false;
    bool m_dirty = false;
    QString m_error;

    QImage m_image;
    int m_frames = 0;
    int m_fps = 0;
    QTimer m_fpsTimer;

    Qt::MouseButtons m_buttons;
    QSet<quint32> m_pressed;
    double m_wheelX = 0;
    double m_wheelY = 0;
    QSize m_requested;
};
