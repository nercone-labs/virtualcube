import QtQuick
import QtQuick.Controls as Controls
import QtQuick.Layouts
import QtCore
import org.kde.kirigami as Kirigami
import VirtualCube
import "Util.js" as Util

// The machine's screen, with what to do when there is none.
Item {
    id: view

    property string machineId
    property var summary: ({})
    property var details: null
    // The tab is shown: the screen draws only then.
    property bool shown: true

    readonly property string state: summary.state || "stopped"
    readonly property bool active: Util.active(state)
    readonly property bool integrated: details ? details.config.display.mode === "integrated" : true

    signal startRequested()
    signal openHost()
    signal detach()

    ColumnLayout {
        anchors.fill: parent
        spacing: 0

        // What the machine started without, and how to get it.
        Kirigami.InlineMessage {
            id: notices
            Layout.fillWidth: true
            position: Kirigami.InlineMessage.Position.Header
            property bool dismissed: false
            visible: view.active && !dismissed && view.summary.notices !== undefined && view.summary.notices.length > 0
            type: Kirigami.MessageType.Information
            text: view.summary.notices ? view.summary.notices.map(n => qsTranslate("Engine", n)).join("\n") : ""
            showCloseButton: true
            onVisibleChanged: if (!visible && view.active) dismissed = true
            actions: Kirigami.Action {
                text: qsTr("Host Setup")
                icon.name: "preferences-system"
                onTriggered: view.openHost()
            }
            Connections {
                target: view
                function onActiveChanged() {
                    notices.dismissed = false
                }
            }
        }

        Rectangle {
            Layout.fillWidth: true
            Layout.fillHeight: true
            color: "black"

            DisplayItem {
                id: screen
                anchors.fill: parent
                machineId: view.shown && view.active && view.integrated ? view.machineId : ""
                interactive: view.state === "running" || view.state === "stopping"
                autoResize: scaleBox.currentIndex === 0
                scaleMode: scaleBox.currentIndex === 2 ? "actual" : "fit"
                visible: ready
                onHostKeyPressed: applicationWindow().showPassiveNotification(qsTr("The keyboard is the host's again. Click the screen to give it back."))
            }

            // No picture: off, starting, or shown elsewhere.
            Kirigami.PlaceholderMessage {
                anchors.centerIn: parent
                width: parent.width - Kirigami.Units.gridUnit * 4
                visible: !screen.visible
                Kirigami.Theme.colorSet: Kirigami.Theme.Complementary
                Kirigami.Theme.inherit: false
                icon.name: {
                    if (view.summary.last_error && !view.active) return "dialog-error"
                    return view.active ? "video-display" : "system-shutdown"
                }
                text: {
                    if (view.state === "starting") return qsTr("Starting…")
                    if (!view.active) return view.summary.last_error ? qsTr("The machine stopped") : qsTr("The machine is off")
                    if (!view.integrated) return view.details && view.details.config.display.mode === "window" ? qsTr("The screen is in QEMU's window") : qsTr("This machine has no screen")
                    return screen.error ? qsTr("Waiting for the screen…") : qsTr("Connecting to the screen…")
                }
                explanation: !view.active && view.summary.last_error ? view.summary.last_error : ""
                helpfulAction: Kirigami.Action {
                    enabled: view.state === "stopped"
                    text: qsTr("Start")
                    icon.name: "media-playback-start"
                    onTriggered: view.startRequested()
                }
                Controls.BusyIndicator {
                    Layout.alignment: Qt.AlignHCenter
                    visible: view.state === "starting" || (view.active && view.integrated && !screen.ready)
                    running: visible
                }
            }
        }

        // The screen's controls.
        Controls.ToolBar {
            Layout.fillWidth: true
            visible: view.active && view.integrated
            position: Controls.ToolBar.Footer

            RowLayout {
                anchors.fill: parent
                spacing: Kirigami.Units.smallSpacing

                Kirigami.Icon {
                    source: screen.grabbed ? "input-keyboard" : "input-mouse"
                    implicitWidth: Kirigami.Units.iconSizes.small
                    implicitHeight: implicitWidth
                }
                Controls.Label {
                    Layout.fillWidth: true
                    elide: Text.ElideRight
                    font: Kirigami.Theme.smallFont
                    text: {
                        if (!screen.ready) return ""
                        var parts = [screen.frameWidth + "×" + screen.frameHeight]
                        if (screen.agentSource) parts.push(qsTr("captured by the guest agent"))
                        parts.push(screen.grabbed ? qsTr("Ctrl+Alt+G releases the keyboard") : qsTr("Click the screen to type in the guest"))
                        return parts.join("  ·  ")
                    }
                }
                Controls.ComboBox {
                    id: scaleBox
                    implicitContentWidthPolicy: Controls.ComboBox.WidestText
                    model: [qsTr("Resize the guest"), qsTr("Scale"), qsTr("Actual size")]
                    currentIndex: 0
                    Controls.ToolTip.text: qsTr("How the screen fits the window")
                    Controls.ToolTip.visible: hovered
                }
                Controls.ToolButton {
                    icon.name: "input-keyboard"
                    text: qsTr("Keys")
                    display: Controls.AbstractButton.IconOnly
                    Controls.ToolTip.text: qsTr("Send keys the host would take")
                    Controls.ToolTip.visible: hovered
                    onClicked: keysMenu.popup()
                    Controls.Menu {
                        id: keysMenu
                        Controls.MenuItem {
                            text: "Ctrl+Alt+Delete"
                            onTriggered: screen.sendCombo([29, 56, 111])
                        }
                        Controls.MenuItem {
                            text: "Ctrl+Alt+Backspace"
                            onTriggered: screen.sendCombo([29, 56, 14])
                        }
                        Controls.MenuItem {
                            text: "Alt+Tab"
                            onTriggered: screen.sendCombo([56, 15])
                        }
                        Controls.MenuItem {
                            text: "Alt+F4"
                            onTriggered: screen.sendCombo([56, 62])
                        }
                        Controls.MenuItem {
                            text: qsTr("Print Screen")
                            onTriggered: screen.sendCombo([99])
                        }
                        Controls.MenuItem {
                            text: qsTr("Super (Windows key)")
                            onTriggered: screen.sendCombo([125])
                        }
                        Controls.MenuSeparator {}
                        Repeater {
                            model: 7
                            delegate: Controls.MenuItem {
                                required property int index
                                text: "Ctrl+Alt+F" + (index + 1)
                                onTriggered: screen.sendCombo([29, 56, 59 + index])
                            }
                        }
                    }
                }
                Controls.ToolButton {
                    icon.name: "camera-photo"
                    text: qsTr("Screenshot")
                    display: Controls.AbstractButton.IconOnly
                    Controls.ToolTip.text: qsTr("Save the screen to Pictures")
                    Controls.ToolTip.visible: hovered
                    onClicked: {
                        var name = (view.summary.name || "screen").replace(/[\/ ]/g, "-") + "-" + Qt.formatDateTime(new Date(), "yyyyMMdd-hhmmss") + ".png"
                        var dir = StandardPaths.writableLocation(StandardPaths.PicturesLocation)
                        var path = EngineClient.toLocalFile(dir) + "/" + name
                        if (screen.saveImage(path)) applicationWindow().showPassiveNotification(qsTr("Saved %1").arg(path))
                        else applicationWindow().showPassiveNotification(qsTr("The screenshot could not be saved."))
                    }
                }
                Controls.ToolButton {
                    icon.name: "window-new"
                    text: qsTr("Open in a Window")
                    display: Controls.AbstractButton.IconOnly
                    Controls.ToolTip.text: text
                    Controls.ToolTip.visible: hovered
                    onClicked: view.detach()
                }
            }
        }
    }
}
