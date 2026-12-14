import QtQuick
import QtQuick.Controls as Controls
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import org.kde.kirigamiaddons.formcard as FormCard
import VirtualCube
import "Util.js" as Util

// What the machine is and does: its state, usage, the guest, and its hardware.
Controls.ScrollView {
    id: view

    property string machineId
    property var summary: ({})
    property var details: null
    property var history: []

    signal openHost()

    readonly property bool active: Util.active(summary.state)
    readonly property var config: details ? details.config : null
    readonly property var runtime: details ? details.runtime : null
    readonly property var guest: summary.guest || ({})
    property real now: Date.now() / 1000

    contentWidth: availableWidth
    Controls.ScrollBar.horizontal.policy: Controls.ScrollBar.AlwaysOff

    Timer {
        interval: 1000
        repeat: true
        running: view.visible && view.active
        onTriggered: view.now = Date.now() / 1000
    }
    Connections {
        target: MachineModel
        function onDataChanged() {
            view.history = MachineModel.cpuHistory(view.machineId)
        }
    }

    ColumnLayout {
        width: view.availableWidth
        spacing: 0

        // Why it stopped.
        Kirigami.InlineMessage {
            Layout.fillWidth: true
            Layout.margins: Kirigami.Units.largeSpacing
            visible: !view.active && !!view.summary.last_error
            type: Kirigami.MessageType.Error
            text: view.summary.last_error || ""
        }
        Kirigami.InlineMessage {
            Layout.fillWidth: true
            Layout.margins: Kirigami.Units.largeSpacing
            visible: !!view.summary.config_error
            type: Kirigami.MessageType.Error
            text: view.summary.config_error || ""
        }

        FormCard.FormHeader {
            title: qsTr("Status")
        }
        FormCard.FormCard {
            FormCard.FormTextDelegate {
                text: Util.stateLabel(view.summary.state)
                description: {
                    if (!view.active || !view.runtime) return Util.osLabel(view.summary.os)
                    var up = view.summary.started_at ? qsTr("up %1").arg(Util.duration(view.now - view.summary.started_at)) : ""
                    var accel = view.runtime.accelerator === "tcg" ? qsTr("software emulation (no KVM): slow") : "KVM"
                    return [up, "QEMU " + view.runtime.qemu_version, accel].filter(s => s).join(" · ")
                }
                icon.name: view.active ? "media-playback-start" : "system-shutdown"
            }
            FormCard.FormDelegateSeparator { visible: view.active }
            FormCard.AbstractFormDelegate {
                visible: view.active
                background: null
                contentItem: ColumnLayout {
                    spacing: Kirigami.Units.smallSpacing
                    Controls.Label {
                        text: qsTr("CPU %1 of one core").arg(Util.percent(view.summary.usage ? view.summary.usage.cpu : 0))
                    }
                    Sparkline {
                        Layout.fillWidth: true
                        Layout.preferredHeight: Kirigami.Units.gridUnit * 3
                        values: view.history
                        maximum: Math.max(1, view.config ? view.config.cpu.vcpus : 1)
                    }
                    RowLayout {
                        Layout.fillWidth: true
                        spacing: Kirigami.Units.largeSpacing * 2
                        ColumnLayout {
                            Layout.fillWidth: true
                            Layout.preferredWidth: 1
                            Controls.Label {
                                text: qsTr("Memory")
                                color: Kirigami.Theme.disabledTextColor
                            }
                            Controls.Label {
                                text: view.summary.usage ? qsTr("%1 of %2").arg(Util.bytes(view.summary.usage.memory)).arg(Util.mib(view.summary.memory_mib)) : ""
                            }
                        }
                        ColumnLayout {
                            Layout.fillWidth: true
                            Layout.preferredWidth: 1
                            Controls.Label {
                                text: qsTr("Disk")
                                color: Kirigami.Theme.disabledTextColor
                            }
                            Controls.Label {
                                text: view.summary.usage ? qsTr("read %1, write %2").arg(Util.rate(view.summary.usage.disk_read)).arg(Util.rate(view.summary.usage.disk_write)) : ""
                            }
                        }
                    }
                }
            }
        }

        FormCard.FormHeader {
            title: qsTr("Guest")
            visible: view.active
        }
        FormCard.FormCard {
            visible: view.active
            FormCard.FormTextDelegate {
                visible: !view.guest.connected
                icon.name: "dialog-information"
                text: qsTr("No guest agent")
                description: qsTr("Install the guest tools in the guest, from the VirtualCUBE Guest Tools CD in its drive: they share the clipboard, fit the screen to the window and shut down cleanly.")
                textItem.wrapMode: Text.Wrap
            }
            FormCard.FormTextDelegate {
                visible: !!view.guest.connected
                icon.name: "computer"
                text: view.guest.os_name || qsTr("Guest")
                description: [view.guest.hostname, view.guest.kernel].filter(s => s).join(" · ")
            }
            FormCard.FormDelegateSeparator { visible: !!view.guest.connected && view.guest.addresses && view.guest.addresses.length > 0 }
            FormCard.FormButtonDelegate {
                visible: !!view.guest.connected && view.guest.addresses && view.guest.addresses.length > 0
                icon.name: "network-wired"
                text: view.guest.addresses ? view.guest.addresses.join(", ") : ""
                description: qsTr("Addresses (click to copy)")
                onClicked: {
                    EngineClient.copyText(view.guest.addresses[0])
                    applicationWindow().showPassiveNotification(qsTr("Copied %1").arg(view.guest.addresses[0]))
                }
            }
            FormCard.FormDelegateSeparator { visible: !!view.guest.gpu_renderer }
            FormCard.FormTextDelegate {
                visible: !!view.guest.gpu_renderer
                icon.name: "video-card"
                text: view.guest.gpu_renderer || ""
                description: view.guest.gpu_apis ? view.guest.gpu_apis.join(", ") : ""
            }
        }

        FormCard.FormHeader {
            title: qsTr("Hardware")
        }
        FormCard.FormCard {
            FormCard.FormTextDelegate {
                icon.name: "cpu"
                text: view.config ? qsTr("%n virtual CPU(s)", "", view.config.cpu.vcpus) : ""
                description: view.config ? view.config.cpu.model : ""
            }
            FormCard.FormDelegateSeparator {}
            FormCard.FormTextDelegate {
                icon.name: "media-flash"
                text: view.config ? qsTr("%1 of memory").arg(Util.mib(view.config.memory.size_mib)) : ""
            }
            FormCard.FormDelegateSeparator {}
            FormCard.FormTextDelegate {
                icon.name: "video-card"
                text: {
                    if (!view.config) return ""
                    switch (view.config.gpu.mode) {
                    case "virtio3d": return view.config.gpu.venus ? qsTr("3D graphics with Vulkan") : qsTr("3D graphics")
                    case "passthrough": return qsTr("A passed-through GPU")
                    default: return qsTr("Basic graphics")
                    }
                }
                description: view.config && view.config.gpu.mode === "virtio3d" && !HostState.has("3d") ? qsTr("This host has no 3D yet: the machine runs with Basic graphics until it does.") : ""
                textItem.wrapMode: Text.Wrap
            }
            Repeater {
                model: view.details ? view.details.disks : []
                delegate: ColumnLayout {
                    required property var modelData
                    spacing: 0
                    Layout.fillWidth: true
                    FormCard.FormDelegateSeparator {}
                    FormCard.FormTextDelegate {
                        icon.name: "drive-harddisk"
                        text: qsTr("Disk %1: %2").arg(modelData.index + 1).arg(Util.bytes(modelData.virtual_size))
                        description: modelData.exists ? qsTr("%1 used · %2").arg(Util.bytes(modelData.actual_size)).arg(modelData.path) : qsTr("Missing: %1").arg(modelData.path)
                        descriptionItem.elide: Text.ElideMiddle
                    }
                }
            }
            Repeater {
                model: view.config ? view.config.cdroms : []
                delegate: ColumnLayout {
                    required property var modelData
                    spacing: 0
                    Layout.fillWidth: true
                    FormCard.FormDelegateSeparator {}
                    FormCard.FormTextDelegate {
                        icon.name: "media-optical"
                        text: Util.fileName(modelData)
                        description: modelData
                        descriptionItem.elide: Text.ElideMiddle
                    }
                }
            }
        }

        FormCard.FormHeader {
            title: qsTr("Running")
            visible: !!view.runtime
        }
        FormCard.FormCard {
            visible: !!view.runtime
            FormCard.FormTextDelegate {
                text: view.runtime ? view.runtime.qemu : ""
                description: view.runtime ? qsTr("Process %1").arg(view.runtime.pid) : ""
                icon.name: "utilities-terminal"
            }
        }

        Item {
            Layout.preferredHeight: Kirigami.Units.gridUnit
        }
    }
}
