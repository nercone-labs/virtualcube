import QtQuick
import QtQuick.Controls as Controls
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import VirtualCube

// A machine's screen in a window of its own, which can fill the screen.
Kirigami.ApplicationWindow {
    id: win

    property string machineId
    property int revision: 0
    readonly property var summary: revision, MachineModel.get(machineId)

    title: (summary.name || "") + " — VirtualCUBE"
    width: Kirigami.Units.gridUnit * 64
    height: Kirigami.Units.gridUnit * 40
    pageStack.globalToolBar.style: Kirigami.ApplicationHeaderStyle.None

    onClosing: destroy()

    Connections {
        target: MachineModel
        function onMachineChanged() {
            win.revision++
        }
    }

    function toggleFullScreen() {
        win.visibility = win.visibility === Window.FullScreen ? Window.Windowed : Window.FullScreen
    }

    Rectangle {
        anchors.fill: parent
        color: "black"

        DisplayItem {
            id: screen
            anchors.fill: parent
            machineId: win.machineId
            autoResize: true
            focus: true
            onHostKeyPressed: bar.visible = true
            Component.onCompleted: forceActiveFocus()
        }

        Controls.Label {
            anchors.centerIn: parent
            visible: !screen.ready
            color: "white"
            text: summary.state === "running" ? qsTr("Waiting for the screen…") : qsTr("The machine is off")
        }

        // A bar at the top edge, shown when the pointer reaches it or after the host key.
        MouseArea {
            anchors.top: parent.top
            anchors.left: parent.left
            anchors.right: parent.right
            height: 4
            hoverEnabled: true
            onEntered: bar.visible = true
        }

        Controls.ToolBar {
            id: bar
            anchors.top: parent.top
            anchors.horizontalCenter: parent.horizontalCenter
            visible: win.visibility !== Window.FullScreen
            opacity: 0.92
            RowLayout {
                Controls.Label {
                    text: win.summary.name || ""
                    leftPadding: Kirigami.Units.largeSpacing
                    font.weight: Font.DemiBold
                }
                Controls.ToolButton {
                    icon.name: "input-keyboard"
                    text: "Ctrl+Alt+Delete"
                    display: Controls.AbstractButton.IconOnly
                    Controls.ToolTip.text: text
                    Controls.ToolTip.visible: hovered
                    onClicked: screen.sendCombo([29, 56, 111])
                }
                Controls.ToolButton {
                    icon.name: win.visibility === Window.FullScreen ? "view-restore" : "view-fullscreen"
                    text: win.visibility === Window.FullScreen ? qsTr("Leave full screen") : qsTr("Full screen")
                    display: Controls.AbstractButton.IconOnly
                    Controls.ToolTip.text: text + " (F11)"
                    Controls.ToolTip.visible: hovered
                    onClicked: {
                        win.toggleFullScreen()
                        screen.forceActiveFocus()
                    }
                }
                Controls.ToolButton {
                    icon.name: "go-up"
                    visible: win.visibility === Window.FullScreen
                    text: qsTr("Hide")
                    display: Controls.AbstractButton.IconOnly
                    onClicked: {
                        bar.visible = false
                        screen.forceActiveFocus()
                    }
                }
            }
        }
    }

    Shortcut {
        sequence: "F11"
        enabled: !screen.grabbed
        onActivated: win.toggleFullScreen()
    }
}
