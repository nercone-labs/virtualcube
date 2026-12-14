import QtQuick
import QtQuick.Controls as Controls
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import VirtualCube

// Says the host lacks something a setting needs, and offers to install it. The setting
// itself stays as chosen: the machine gets it as soon as the host has it.
Kirigami.InlineMessage {
    id: msg

    // The capability (`3d`, `tpm`…) the setting needs.
    property string capability
    readonly property var cap: HostState.capability(capability)

    Layout.fillWidth: true
    visible: cap !== null && !cap.available
    type: Kirigami.MessageType.Warning
    text: cap ? qsTranslate("Engine", cap.detail) + (cap.fix ? "\n" + qsTranslate("Engine", cap.fix.description) : "") : ""
    actions: [
        Kirigami.Action {
            visible: msg.cap !== null && msg.cap.fix !== null && msg.cap.fix !== undefined && msg.cap.fix.automatic
            enabled: !HostState.fixing
            icon.name: "install"
            text: HostState.fixing ? HostState.fixText : qsTr("Install")
            onTriggered: HostState.fix([msg.cap.fix.id])
        },
        Kirigami.Action {
            visible: msg.cap !== null && msg.cap.fix !== null && msg.cap.fix !== undefined
            icon.name: "edit-copy"
            text: qsTr("Copy command")
            onTriggered: EngineClient.copyText(msg.cap.fix.command)
        }
    ]
}
