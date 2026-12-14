import QtQuick
import QtQuick.Controls as Controls
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import VirtualCube

// QEMU's log of the machine's current or last run.
ColumnLayout {
    id: view

    property string machineId
    property bool active: false
    property bool shown: false

    spacing: 0

    function reload() {
        EngineClient.call("vm.log", { id: machineId, lines: 500 }, function (r, e) {
            area.text = e ? e.message : (r || qsTr("Nothing logged yet."))
            if (follow.checked) area.cursorPosition = area.length
        })
    }

    onShownChanged: if (shown) reload()
    onMachineIdChanged: if (shown) reload()

    Timer {
        interval: 3000
        repeat: true
        running: view.shown && view.active && follow.checked
        onTriggered: view.reload()
    }

    Controls.ScrollView {
        Layout.fillWidth: true
        Layout.fillHeight: true
        Controls.TextArea {
            id: area
            readOnly: true
            wrapMode: TextEdit.Wrap
            font.family: "monospace"
            textFormat: TextEdit.PlainText
            background: null
        }
    }

    Controls.ToolBar {
        Layout.fillWidth: true
        position: Controls.ToolBar.Footer
        RowLayout {
            anchors.fill: parent
            Controls.CheckBox {
                id: follow
                text: qsTr("Follow")
                checked: true
            }
            Item {
                Layout.fillWidth: true
            }
            Controls.Button {
                text: qsTr("Copy")
                icon.name: "edit-copy"
                onClicked: EngineClient.copyText(area.text)
            }
            Controls.Button {
                text: qsTr("Refresh")
                icon.name: "view-refresh"
                onClicked: view.reload()
            }
        }
    }
}
