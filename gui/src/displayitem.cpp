#include "displayitem.h"
#include "engineclient.h"
#include "keymap.h"
#include "paths.h"

#include <QGuiApplication>
#include <QJsonArray>
#include <QJsonObject>
#include <QKeyEvent>
#include <QQuickWindow>
#include <QSGSimpleTextureNode>
#include <QSGTexture>

namespace
{
constexpr int PixelsOffset = 4096;
constexpr quint32 Magic = 0x43534356; // "VCSC", little-endian

int buttonBits(Qt::MouseButtons b)
{
    int out = 0;
    if (b & Qt::LeftButton) {
        out |= 1;
    }
    if (b & Qt::MiddleButton) {
        out |= 2;
    }
    if (b & Qt::RightButton) {
        out |= 4;
    }
    if (b & Qt::BackButton) {
        out |= 32;
    }
    if (b & Qt::ForwardButton) {
        out |= 64;
    }
    return out;
}
}

DisplayItem::DisplayItem(QQuickItem *parent)
    : QQuickItem(parent)
{
    setFlag(ItemHasContents, true);
    setFlag(ItemIsFocusScope, false);
    setAcceptedMouseButtons(Qt::AllButtons);
    setAcceptHoverEvents(true);
    setClip(true);
    m_reconnect.setSingleShot(true);
    connect(&m_reconnect, &QTimer::timeout, this, &DisplayItem::reconnect);
    m_resizeTimer.setSingleShot(true);
    connect(&m_resizeTimer, &QTimer::timeout, this, &DisplayItem::requestResize);
    m_throttle.setSingleShot(true);
    connect(&m_throttle, &QTimer::timeout, this, &DisplayItem::waitFrame);
    m_fpsTimer.setInterval(1000);
    connect(&m_fpsTimer, &QTimer::timeout, this, [this] {
        if (m_fps != m_frames) {
            m_fps = m_frames;
            Q_EMIT fpsChanged();
        }
        m_frames = 0;
    });
    m_fpsTimer.start();
    m_lastFrame.start();
}

DisplayItem::~DisplayItem()
{
    delete m_conn;
    unmapShm();
}

QString DisplayItem::machineId() const
{
    return m_machineId;
}

void DisplayItem::setMachineId(const QString &id)
{
    if (id == m_machineId) {
        return;
    }
    m_machineId = id;
    Q_EMIT machineIdChanged();
    m_requested = {};
    reconnect();
}

bool DisplayItem::interactive() const
{
    return m_interactive;
}

void DisplayItem::setInteractive(bool on)
{
    if (on == m_interactive) {
        return;
    }
    m_interactive = on;
    setAcceptedMouseButtons(on ? Qt::AllButtons : Qt::NoButton);
    setAcceptHoverEvents(on);
    if (!on) {
        releaseKeys();
    }
    Q_EMIT interactiveChanged();
    Q_EMIT grabbedChanged();
}

int DisplayItem::maxFps() const
{
    return m_maxFps;
}

void DisplayItem::setMaxFps(int fps)
{
    if (fps != m_maxFps) {
        m_maxFps = fps;
        Q_EMIT maxFpsChanged();
    }
}

QString DisplayItem::scaleMode() const
{
    return m_scaleMode;
}

void DisplayItem::setScaleMode(const QString &mode)
{
    if (mode != m_scaleMode) {
        m_scaleMode = mode;
        Q_EMIT scaleModeChanged();
        update();
    }
}

bool DisplayItem::autoResize() const
{
    return m_autoResize;
}

void DisplayItem::setAutoResize(bool on)
{
    if (on != m_autoResize) {
        m_autoResize = on;
        Q_EMIT autoResizeChanged();
        if (on) {
            m_requested = {};
            m_resizeTimer.start(100);
        }
    }
}

int DisplayItem::frameWidth() const
{
    return m_width;
}

int DisplayItem::frameHeight() const
{
    return m_height;
}

bool DisplayItem::ready() const
{
    return m_ready && m_shm;
}

bool DisplayItem::agentSource() const
{
    return m_agent;
}

QString DisplayItem::error() const
{
    return m_error;
}

int DisplayItem::fps() const
{
    return m_fps;
}

bool DisplayItem::grabbed() const
{
    return m_interactive && hasActiveFocus();
}

void DisplayItem::setError(const QString &error)
{
    if (error != m_error) {
        m_error = error;
        Q_EMIT errorChanged();
    }
}

void DisplayItem::reconnect()
{
    m_reconnect.stop();
    m_throttle.stop();
    delete m_conn;
    m_conn = nullptr;
    m_waiting = false;
    m_seq = 0;
    if (m_machineId.isEmpty()) {
        unmapShm();
        update();
        return;
    }
    m_conn = new EngineConnection(this);
    connect(m_conn, &EngineConnection::connected, this, &DisplayItem::open);
    connect(m_conn, &EngineConnection::failed, this, [this] { m_reconnect.start(1000); });
    connect(m_conn, &EngineConnection::disconnected, this, [this] { m_reconnect.start(500); });
    m_conn->connectTo(Paths::socketPath());
}

void DisplayItem::open()
{
    if (!m_conn) {
        return;
    }
    m_conn->call(QStringLiteral("display.open"), QJsonObject{{QStringLiteral("id"), m_machineId}}, [this](const QJsonValue &result, const QJsonObject &error) {
        if (!error.isEmpty()) {
            // Not running (yet): try again soon; it may be starting.
            setError(error.value(QStringLiteral("message")).toString());
            if (m_ready) {
                m_ready = false;
                Q_EMIT readyChanged();
            }
            m_reconnect.start(1500);
            return;
        }
        setError(QString());
        onFrame(result.toObject());
        waitFrame();
    });
}

void DisplayItem::waitFrame()
{
    if (!m_conn || m_waiting || !m_conn->isConnected()) {
        return;
    }
    m_waiting = true;
    const QJsonObject p{{QStringLiteral("after"), double(m_seq)}, {QStringLiteral("timeout_ms"), 2000}};
    m_conn->call(QStringLiteral("display.wait"), p, [this](const QJsonValue &result, const QJsonObject &error) {
        m_waiting = false;
        if (!error.isEmpty()) {
            if (error.value(QStringLiteral("code")).toString() != QLatin1String("disconnected")) {
                m_reconnect.start(1000);
            }
            return;
        }
        const QJsonObject frame = result.toObject();
        if (frame.value(QStringLiteral("closed")).toBool()) {
            // The machine stopped; look again later (it may be restarted).
            m_ready = false;
            Q_EMIT readyChanged();
            m_reconnect.start(1500);
            return;
        }
        onFrame(frame);
        const int interval = m_maxFps > 0 ? 1000 / m_maxFps : 0;
        const qint64 since = m_lastFrame.elapsed();
        if (interval > 0 && since < interval) {
            m_throttle.start(int(interval - since));
        } else {
            waitFrame();
        }
    });
}

void DisplayItem::onFrame(const QJsonObject &frame)
{
    const int w = frame.value(QStringLiteral("width")).toInt();
    const int h = frame.value(QStringLiteral("height")).toInt();
    const QString shm = frame.value(QStringLiteral("shm")).toString();
    const bool ready = frame.value(QStringLiteral("ready")).toBool() && w > 0 && h > 0 && !shm.isEmpty();
    const quint64 seq = quint64(frame.value(QStringLiteral("seq")).toDouble());
    const bool agent = frame.value(QStringLiteral("agent")).toBool();
    if (ready && (shm != m_shmPath || w != m_width || h != m_height)) {
        if (!mapShm(shm, w, h)) {
            m_reconnect.start(1000);
            return;
        }
        Q_EMIT frameSizeChanged();
        if (m_autoResize) {
            m_resizeTimer.start(300);
        }
    }
    if (ready != m_ready || agent != m_agent) {
        m_ready = ready;
        m_agent = agent;
        Q_EMIT readyChanged();
    }
    if (seq != m_seq || m_image.isNull()) {
        m_dirty = true;
        m_lastFrame.restart();
        update();
    }
    m_seq = seq;
}

bool DisplayItem::mapShm(const QString &path, int width, int height)
{
    unmapShm();
    m_shmFile.setFileName(path);
    if (!m_shmFile.open(QIODevice::ReadOnly)) {
        setError(tr("Cannot open the screen: %1").arg(m_shmFile.errorString()));
        return false;
    }
    const qint64 size = m_shmFile.size();
    if (size < PixelsOffset) {
        m_shmFile.close();
        return false;
    }
    m_shm = m_shmFile.map(0, size);
    if (!m_shm) {
        m_shmFile.close();
        return false;
    }
    quint32 header[5];
    memcpy(header, m_shm, sizeof header);
    const int stride = int(header[4]);
    if (header[0] != Magic || int(header[2]) != width || int(header[3]) != height || stride < width * 4 || PixelsOffset + qint64(stride) * height > size) {
        unmapShm();
        return false;
    }
    m_shmSize = size;
    m_shmPath = path;
    m_width = width;
    m_height = height;
    m_stride = stride;
    return true;
}

void DisplayItem::unmapShm()
{
    if (m_shm) {
        m_shmFile.unmap(m_shm);
        m_shm = nullptr;
    }
    m_shmFile.close();
    m_shmPath.clear();
    m_shmSize = 0;
}

QRectF DisplayItem::pictureRect() const
{
    if (m_width <= 0 || m_height <= 0) {
        return {};
    }
    const qreal w = width();
    const qreal h = height();
    if (m_scaleMode == QLatin1String("stretch")) {
        return QRectF(0, 0, w, h);
    }
    if (m_scaleMode == QLatin1String("actual")) {
        const qreal dpr = window() ? window()->effectiveDevicePixelRatio() : 1.0;
        const QSizeF s(m_width / dpr, m_height / dpr);
        return QRectF(QPointF((w - s.width()) / 2, (h - s.height()) / 2), s);
    }
    const qreal scale = qMin(w / m_width, h / m_height);
    const QSizeF s(m_width * scale, m_height * scale);
    return QRectF(QPointF((w - s.width()) / 2, (h - s.height()) / 2), s);
}

QSGNode *DisplayItem::updatePaintNode(QSGNode *old, UpdatePaintNodeData *)
{
    auto *node = static_cast<QSGSimpleTextureNode *>(old);
    if (!m_shm || !m_ready) {
        delete node;
        m_image = QImage();
        return nullptr;
    }
    if (!node) {
        node = new QSGSimpleTextureNode;
        node->setOwnsTexture(true);
    }
    if (m_dirty || !node->texture()) {
        // A copy: the shared memory may be unmapped (on a resize) before the texture is
        // uploaded, and the engine keeps writing to it.
        const QImage wrapped(m_shm + PixelsOffset, m_width, m_height, m_stride, QImage::Format_RGB32);
        m_image = wrapped.copy();
        QSGTexture *texture = window()->createTextureFromImage(m_image);
        node->setTexture(texture);
        m_dirty = false;
        m_frames++;
    }
    const QRectF rect = pictureRect();
    const bool oneToOne = qFuzzyCompare(rect.width() * window()->effectiveDevicePixelRatio(), qreal(m_width));
    node->setFiltering(oneToOne ? QSGTexture::Nearest : QSGTexture::Linear);
    node->setRect(rect);
    return node;
}

void DisplayItem::geometryChange(const QRectF &newGeometry, const QRectF &oldGeometry)
{
    QQuickItem::geometryChange(newGeometry, oldGeometry);
    update();
    if (m_autoResize && newGeometry.size() != oldGeometry.size()) {
        m_resizeTimer.start(400);
    }
}

void DisplayItem::requestResize()
{
    if (!m_autoResize || m_machineId.isEmpty() || !window() || width() < 64 || height() < 64) {
        return;
    }
    const qreal dpr = window()->effectiveDevicePixelRatio();
    // Even sizes: some guests' drivers round odd ones and then ask again.
    const QSize want(int(width() * dpr) & ~1, int(height() * dpr) & ~1);
    if (want == m_requested || (want.width() == m_width && want.height() == m_height)) {
        return;
    }
    m_requested = want;
    const QJsonObject p{{QStringLiteral("id"), m_machineId},
                        {QStringLiteral("width"), want.width()},
                        {QStringLiteral("height"), want.height()},
                        {QStringLiteral("scale_permille"), int(dpr * 1000)}};
    EngineClient::instance()->call(QStringLiteral("vm.resize_display"), p, [this](const QJsonValue &taken, const QJsonObject &error) {
        // Nobody took it (the guest agent is not up yet): ask again later.
        if (!error.isEmpty() || !taken.toBool()) {
            m_requested = {};
            m_resizeTimer.start(3000);
        }
    });
}

QPoint DisplayItem::toGuest(QPointF pos, bool *inside) const
{
    const QRectF r = pictureRect();
    if (r.isEmpty()) {
        if (inside) {
            *inside = false;
        }
        return {};
    }
    const qreal x = (pos.x() - r.x()) * m_width / r.width();
    const qreal y = (pos.y() - r.y()) * m_height / r.height();
    if (inside) {
        *inside = x >= 0 && y >= 0 && x < m_width && y < m_height;
    }
    return QPoint(qBound(0, int(x), m_width - 1), qBound(0, int(y), m_height - 1));
}

void DisplayItem::sendPointer(QPointF pos, Qt::MouseButtons buttons)
{
    if (!m_conn || !m_ready || !m_interactive) {
        return;
    }
    const QPoint p = toGuest(pos);
    m_conn->notify(QStringLiteral("input.pointer"), QJsonObject{{QStringLiteral("x"), p.x()}, {QStringLiteral("y"), p.y()}, {QStringLiteral("buttons"), buttonBits(buttons)}});
}

bool DisplayItem::event(QEvent *e)
{
    // While the guest has the keyboard, the window's shortcuts do not fire: every key is
    // the guest's, except the host key.
    if (e->type() == QEvent::ShortcutOverride && grabbed()) {
        e->accept();
        return true;
    }
    return QQuickItem::event(e);
}

void DisplayItem::sendKey(QKeyEvent *e, bool down)
{
    if (!m_conn) {
        return;
    }
    const quint32 evdev = Keymap::evdevFor(e);
    if (evdev == 0) {
        return;
    }
    if (down) {
        m_pressed.insert(evdev);
    } else {
        m_pressed.remove(evdev);
    }
    m_conn->notify(QStringLiteral("input.key"),
                   QJsonObject{{QStringLiteral("evdev"), int(evdev)}, {QStringLiteral("keysym"), double(e->nativeVirtualKey())}, {QStringLiteral("down"), down}});
}

void DisplayItem::keyPressEvent(QKeyEvent *e)
{
    if (!m_interactive) {
        QQuickItem::keyPressEvent(e);
        return;
    }
    // The host key: Ctrl+Alt+G gives the keyboard back to the window.
    if (e->key() == Qt::Key_G && (e->modifiers() & Qt::ControlModifier) && (e->modifiers() & Qt::AltModifier)) {
        release();
        Q_EMIT hostKeyPressed();
        e->accept();
        return;
    }
    sendKey(e, true);
    e->accept();
}

void DisplayItem::keyReleaseEvent(QKeyEvent *e)
{
    if (!m_interactive) {
        QQuickItem::keyReleaseEvent(e);
        return;
    }
    if (!e->isAutoRepeat()) {
        sendKey(e, false);
    }
    e->accept();
}

void DisplayItem::releaseKeys()
{
    if (m_conn) {
        for (quint32 code : std::as_const(m_pressed)) {
            m_conn->notify(QStringLiteral("input.key"), QJsonObject{{QStringLiteral("evdev"), int(code)}, {QStringLiteral("keysym"), 0}, {QStringLiteral("down"), false}});
        }
        if (m_buttons != Qt::NoButton) {
            m_buttons = Qt::NoButton;
            m_conn->notify(QStringLiteral("input.pointer"), QJsonObject{{QStringLiteral("x"), 0}, {QStringLiteral("y"), 0}, {QStringLiteral("buttons"), 0}});
        }
    }
    m_pressed.clear();
}

void DisplayItem::sendCombo(const QList<int> &codes)
{
    if (!m_conn) {
        return;
    }
    for (int c : codes) {
        m_conn->notify(QStringLiteral("input.key"), QJsonObject{{QStringLiteral("evdev"), c}, {QStringLiteral("keysym"), 0}, {QStringLiteral("down"), true}});
    }
    for (auto it = codes.rbegin(); it != codes.rend(); ++it) {
        m_conn->notify(QStringLiteral("input.key"), QJsonObject{{QStringLiteral("evdev"), *it}, {QStringLiteral("keysym"), 0}, {QStringLiteral("down"), false}});
    }
}

void DisplayItem::release()
{
    releaseKeys();
    setFocus(false);
    if (window() && window()->contentItem()) {
        window()->contentItem()->forceActiveFocus();
    }
}

bool DisplayItem::saveImage(const QString &path) const
{
    if (!m_shm || !m_ready) {
        return false;
    }
    const QImage wrapped(m_shm + PixelsOffset, m_width, m_height, m_stride, QImage::Format_RGB32);
    return wrapped.save(path, "PNG");
}

void DisplayItem::mousePressEvent(QMouseEvent *e)
{
    if (!m_interactive) {
        e->ignore();
        return;
    }
    forceActiveFocus(Qt::MouseFocusReason);
    m_buttons = e->buttons();
    sendPointer(e->position(), m_buttons);
    e->accept();
}

void DisplayItem::mouseReleaseEvent(QMouseEvent *e)
{
    m_buttons = e->buttons();
    sendPointer(e->position(), m_buttons);
    e->accept();
}

void DisplayItem::mouseMoveEvent(QMouseEvent *e)
{
    sendPointer(e->position(), e->buttons());
    e->accept();
}

void DisplayItem::hoverMoveEvent(QHoverEvent *e)
{
    sendPointer(e->position(), m_buttons);
}

void DisplayItem::wheelEvent(QWheelEvent *e)
{
    if (!m_interactive || !m_conn || !m_ready) {
        e->ignore();
        return;
    }
    // Notches of 120; touchpads send fractions, which add up.
    m_wheelX += e->angleDelta().x();
    m_wheelY += e->angleDelta().y();
    const int dx = int(m_wheelX / 120);
    const int dy = int(m_wheelY / 120);
    m_wheelX -= dx * 120;
    m_wheelY -= dy * 120;
    if (dx != 0 || dy != 0) {
        const QPoint p = toGuest(e->position());
        // Up is negative for the engine; Qt's angle is positive away from the user.
        m_conn->notify(QStringLiteral("input.scroll"), QJsonObject{{QStringLiteral("x"), p.x()}, {QStringLiteral("y"), p.y()}, {QStringLiteral("dx"), dx}, {QStringLiteral("dy"), -dy}});
    }
    e->accept();
}

void DisplayItem::focusInEvent(QFocusEvent *e)
{
    QQuickItem::focusInEvent(e);
    Q_EMIT grabbedChanged();
}

void DisplayItem::focusOutEvent(QFocusEvent *e)
{
    releaseKeys();
    QQuickItem::focusOutEvent(e);
    Q_EMIT grabbedChanged();
}

void DisplayItem::itemChange(ItemChange change, const ItemChangeData &value)
{
    if (change == ItemSceneChange && value.window) {
        update();
    }
    QQuickItem::itemChange(change, value);
}
