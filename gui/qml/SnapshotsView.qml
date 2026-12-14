import QtQuick
import QtQuick.Controls as Controls
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import org.kde.kirigamiaddons.formcard as FormCard
import VirtualCube

// Snapshots of the machine's disks, taken and restored while it is off.
Controls.ScrollView {
    id: view

    property string machineId
    property bool active: false
    property bool shown: false
    property var snapshots: []
    property bool working: false

    contentWidth: availableWidth
    Controls.ScrollBar.horizontal.policy: Controls.ScrollBar.AlwaysOff

    function reload() {
        EngineClient.call("vm.snapshot.list", { id: machineId }, function (r, e) {
            view.snapshots = e ? [] : r
        })
    }

    function act(method, params) {
        working = true
        params.id = machineId
        EngineClient.call(method, params, function (r, e) {
            working = false
            if (e) applicationWindow().showPassiveNotification(e.message, "long")
            view.reload()
        })
    }

    onShownChanged: if (shown) reload()
    onMachineIdChanged: if (shown) reload()

    ColumnLayout {
        width: view.availableWidth
        spacing: 0

        Kirigami.InlineMessage {
            Layout.fillWidth: true
            Layout.margins: Kirigami.Units.largeSpacing
            visible: view.active
            type: Kirigami.MessageType.Information
            text: qsTr("Snapshots are taken and restored while the machine is off.")
        }

        FormCard.FormHeader {
            title: qsTr("Take a snapshot")
        }
        FormCard.FormCard {
            FormCard.FormTextFieldDelegate {
                id: name
                label: qsTr("Name")
                placeholderText: Qt.formatDateTime(new Date(), "yyyy-MM-dd hh:mm")
                enabled: !view.active
            }
            FormCard.FormButtonDelegate {
                icon.name: "camera-photo"
                text: qsTr("Take snapshot")
                enabled: !view.active && !view.working
                onClicked: {
                    view.act("vm.snapshot.create", { name: name.text || name.placeholderText.replace(/:/g, "-") })
                    name.text = ""
                }
            }
        }

        FormCard.FormHeader {
            title: qsTr("Snapshots")
        }
        FormCard.FormCard {
            FormCard.FormTextDelegate {
                visible: view.snapshots.length === 0
                text: qsTr("No snapshots yet.")
                description: qsTr("A snapshot keeps the disks as they are, to come back to later (before an update, say).")
                textItem.wrapMode: Text.Wrap
            }
            Repeater {
                model: view.snapshots
                delegate: FormCard.FormTextDelegate {
                    id: row
                    required property var modelData
                    text: modelData.name
                    description: Qt.formatDateTime(new Date(modelData.created * 1000), Qt.DefaultLocaleShortDate)
                    trailing: RowLayout {
                        Controls.Button {
                            text: qsTr("Restore…")
                            icon.name: "edit-undo"
                            enabled: !view.active && !view.working
                            onClicked: {
                                revertDialog.name = row.modelData.name
                                revertDialog.open()
                            }
                        }
                        Controls.Button {
                            icon.name: "edit-delete"
                            text: qsTr("Delete")
                            display: Controls.AbstractButton.IconOnly
                            enabled: !view.active && !view.working
                            onClicked: view.act("vm.snapshot.delete", { name: row.modelData.name })
                        }
                    }
                }
            }
        }
    }

    Kirigami.PromptDialog {
        id: revertDialog
        property string name
        title: qsTr("Restore %1?").arg(name)
        subtitle: qsTr("The disks go back to how they were then. What changed since is lost.")
        standardButtons: Kirigami.Dialog.Cancel
        customFooterActions: Kirigami.Action {
            text: qsTr("Restore")
            icon.name: "edit-undo"
            onTriggered: {
                revertDialog.close()
                view.act("vm.snapshot.revert", { name: revertDialog.name })
            }
        }
    }
}
