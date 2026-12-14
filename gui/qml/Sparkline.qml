import QtQuick
import org.kde.kirigami as Kirigami

// A small graph of recent values, newest on the right.
Canvas {
    id: canvas
    property var values: []
    // The value at the top; 0 scales to the largest value.
    property real maximum: 1
    property color color: Kirigami.Theme.highlightColor
    property int length: 60

    implicitHeight: Kirigami.Units.gridUnit * 3
    onValuesChanged: requestPaint()
    onWidthChanged: requestPaint()
    onHeightChanged: requestPaint()

    onPaint: {
        var ctx = getContext("2d")
        ctx.reset()
        var v = values || []
        if (v.length < 2) return
        var max = maximum > 0 ? maximum : Math.max.apply(null, v.concat([1e-9]))
        var step = width / (length - 1)
        var x0 = width - (v.length - 1) * step
        ctx.beginPath()
        ctx.moveTo(x0, height)
        for (var i = 0; i < v.length; i++) {
            ctx.lineTo(x0 + i * step, height - Math.min(1, v[i] / max) * (height - 2) - 1)
        }
        ctx.lineTo(width, height)
        ctx.closePath()
        ctx.fillStyle = Qt.rgba(color.r, color.g, color.b, 0.18)
        ctx.fill()
        ctx.beginPath()
        for (var j = 0; j < v.length; j++) {
            var y = height - Math.min(1, v[j] / max) * (height - 2) - 1
            if (j === 0) ctx.moveTo(x0, y); else ctx.lineTo(x0 + j * step, y)
        }
        ctx.strokeStyle = color
        ctx.lineWidth = 1.5
        ctx.stroke()
    }
}
