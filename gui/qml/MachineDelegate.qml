import QtQuick
import QtQuick.Controls as Controls
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import VirtualCube
import "Util.js" as Util

// A machine in the library.
Controls.ItemDelegate {
    id: d

    required property string machineId
    required property string name
    required property string os
    required property string state
    required property int vcpus
    required property var memoryMib
    required property bool hasDisplay
    required property var cpu
    required property var guest
    required property var notices
    required property var lastError
    required property var configError

    readonly property bool active: Util.active(state)

    padding: Kirigami.Units.largeSpacing

    contentItem: RowLayout {
        spacing: Kirigami.Units.largeSpacing

        // A live picture while it runs, its system's icon when it does not.
        Rectangle {
            Layout.preferredWidth: Kirigami.Units.gridUnit * 5
            Layout.preferredHeight: Kirigami.Units.gridUnit * 3
            radius: Kirigami.Units.cornerRadius
            color: d.active ? "black" : Kirigami.Theme.alternateBackgroundColor
            border.color: Qt.rgba(Kirigami.Theme.textColor.r, Kirigami.Theme.textColor.g, Kirigami.Theme.textColor.b, 0.15)
            clip: true

            DisplayItem {
                id: preview
                anchors.fill: parent
                anchors.margins: 1
                interactive: false
                maxFps: 2
                machineId: d.active && d.hasDisplay ? d.machineId : ""
                visible: ready
            }
            Kirigami.Icon {
                anchors.centerIn: parent
                width: Kirigami.Units.iconSizes.medium
                height: width
                visible: !preview.visible
                source: d.configError ? "dialog-error" : Util.osIcon(d.os)
                color: d.active ? "white" : Kirigami.Theme.textColor
            }
        }

        ColumnLayout {
            Layout.fillWidth: true
            spacing: 0
            Controls.Label {
                Layout.fillWidth: true
                text: d.name
                elide: Text.ElideRight
                font.weight: Font.DemiBold
            }
            StateBadge {
                state: d.state
                visible: !d.configError
            }
            Controls.Label {
                Layout.fillWidth: true
                elide: Text.ElideRight
                font: Kirigami.Theme.smallFont
                color: d.configError || d.lastError ? Kirigami.Theme.negativeTextColor : Kirigami.Theme.disabledTextColor
                text: {
                    if (d.configError) return qsTr("Its configuration cannot be read")
                    if (d.lastError && !d.active) return d.lastError
                    if (d.active) {
                        var parts = [qsTr("CPU %1").arg(Util.percent(d.cpu))]
                        if (d.guest && d.guest.connected && d.guest.hostname) parts.push(d.guest.hostname)
                        return parts.join(" · ")
                    }
                    return qsTr("%1 · %2 CPUs · %3").arg(Util.osLabel(d.os)).arg(d.vcpus).arg(Util.mib(d.memoryMib))
                }
            }
        }

        Kirigami.Icon {
            visible: d.notices && d.notices.length > 0 && d.active
            source: "dialog-information"
            implicitWidth: Kirigami.Units.iconSizes.small
            implicitHeight: implicitWidth
            Controls.ToolTip.visible: hover.hovered
            Controls.ToolTip.text: d.notices ? d.notices.map(n => qsTranslate("Engine", n)).join("\n") : ""
            HoverHandler {
                id: hover
            }
        }
    }
}
