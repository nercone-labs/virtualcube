import QtQuick
import QtQuick.Layouts
import QtQuick.Controls as Controls
import org.kde.kirigami as Kirigami
import "Util.js" as Util

// A machine's state: a coloured dot and its name.
RowLayout {
    property string state
    spacing: Kirigami.Units.smallSpacing

    Rectangle {
        implicitWidth: Kirigami.Units.smallSpacing * 2
        implicitHeight: implicitWidth
        radius: width / 2
        color: {
            switch (parent.state) {
            case "running": return Kirigami.Theme.positiveTextColor
            case "paused":
            case "starting":
            case "stopping": return Kirigami.Theme.neutralTextColor
            default: return Kirigami.Theme.disabledTextColor
            }
        }
    }
    Controls.Label {
        text: Util.stateLabel(parent.state)
        color: Kirigami.Theme.disabledTextColor
        font: Kirigami.Theme.smallFont
    }
}
