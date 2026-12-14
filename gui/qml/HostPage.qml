import QtQuick
import QtQuick.Controls as Controls
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import org.kde.kirigamiaddons.formcard as FormCard
import VirtualCube
import "Util.js" as Util

// What this host can give machines, and installing what it lacks.
FormCard.FormCardPage {
    id: page

    title: qsTr("Host Setup")

    readonly property var report: HostState.report

    actions: [
        Kirigami.Action {
            text: qsTr("Check again")
            icon.name: "view-refresh"
            enabled: !HostState.loading
            onTriggered: {
                HostState.refresh(true)
                HostState.loadDevices()
            }
        }
    ]

    Component.onCompleted: HostState.refresh(true)

    Kirigami.InlineMessage {
        Layout.fillWidth: true
        Layout.topMargin: Kirigami.Units.largeSpacing
        Layout.maximumWidth: Kirigami.Units.gridUnit * 30
        Layout.alignment: Qt.AlignHCenter
        visible: HostState.fixing || (HostState.lastFix !== null && HostState.lastFix !== undefined)
        type: HostState.fixing ? Kirigami.MessageType.Information : (HostState.lastFix && HostState.lastFix.ok ? Kirigami.MessageType.Positive : Kirigami.MessageType.Error)
        text: HostState.fixing ? HostState.fixText : (HostState.lastFix ? HostState.lastFix.message : "")
    }

    FormCard.FormHeader {
        title: qsTr("This computer")
    }
    FormCard.FormCard {
        FormCard.FormTextDelegate {
            text: page.report.distro || ""
            description: qsTr("Linux %1 · %2").arg(page.report.kernel || "").arg(page.report.arch || "")
        }
        FormCard.FormDelegateSeparator {}
        FormCard.FormTextDelegate {
            text: page.report.cpu_model || ""
            description: qsTr("%1 CPUs · %2 of memory").arg(page.report.cpus || 0).arg(Util.mib(page.report.memory_mib))
        }
    }

    FormCard.FormHeader {
        title: qsTr("What machines can use")
    }
    FormCard.FormCard {
        FormCard.FormButtonDelegate {
            visible: HostState.missingCount > 0
            icon.name: "install"
            text: HostState.fixing ? HostState.fixText : qsTr("Install everything missing")
            description: page.report.package_manager ? qsTr("Through %1; you may be asked for your password.").arg(page.report.package_manager) : qsTr("No package manager VirtualCUBE can use was found: copy the commands below.")
            enabled: !HostState.fixing && !!page.report.package_manager
            onClicked: HostState.fixAll()
        }
        FormCard.FormDelegateSeparator { visible: HostState.missingCount > 0 }
        Repeater {
            model: HostState.capabilities
            delegate: FormCard.FormTextDelegate {
                id: row
                required property var modelData
                text: {
                    switch (modelData.id) {
                    case "qemu": return qsTr("QEMU")
                    case "kvm": return qsTr("Hardware acceleration (KVM)")
                    case "3d": return qsTr("3D graphics")
                    case "venus": return qsTr("Vulkan in the guest")
                    case "cube": return qsTr("Guest integration (CUBE device)")
                    case "uefi": return qsTr("UEFI firmware")
                    case "secure-boot": return qsTr("Secure Boot")
                    case "tpm": return qsTr("TPM")
                    case "network": return qsTr("Networking")
                    case "sound": return qsTr("Sound")
                    case "qemu-window": return qsTr("QEMU's own window")
                    case "qemu-img": return qsTr("Disk images")
                    case "passthrough": return qsTr("PCI passthrough")
                    case "vhost-net": return qsTr("Fast tap networking")
                    case "guest-tools": return qsTr("Guest tools CD")
                    default: return modelData.id
                    }
                }
                description: qsTranslate("Engine", modelData.detail) + (modelData.fix ? "\n" + qsTranslate("Engine", modelData.fix.description) : "")
                descriptionItem.wrapMode: Text.Wrap
                leading: Kirigami.Icon {
                    source: row.modelData.available ? "emblem-ok-symbolic" : (row.modelData.fix ? "emblem-warning" : "emblem-information")
                    color: row.modelData.available ? Kirigami.Theme.positiveTextColor : Kirigami.Theme.neutralTextColor
                    implicitWidth: Kirigami.Units.iconSizes.smallMedium
                    implicitHeight: implicitWidth
                }
                trailing: RowLayout {
                    visible: !row.modelData.available && !!row.modelData.fix
                    Controls.Button {
                        icon.name: "edit-copy"
                        text: qsTr("Copy command")
                        display: Controls.AbstractButton.IconOnly
                        Controls.ToolTip.text: text
                        Controls.ToolTip.visible: hovered
                        onClicked: EngineClient.copyText(row.modelData.fix.command)
                    }
                    Controls.Button {
                        visible: row.modelData.fix && row.modelData.fix.automatic
                        enabled: !HostState.fixing
                        icon.name: "install"
                        text: row.modelData.fix && row.modelData.fix.relogin ? qsTr("Fix") : qsTr("Install")
                        onClicked: HostState.fix([row.modelData.fix.id])
                    }
                }
            }
        }
    }

    FormCard.FormHeader {
        title: qsTr("QEMU on this host")
    }
    FormCard.FormCard {
        Repeater {
            model: page.report.qemu || []
            delegate: FormCard.FormTextDelegate {
                required property var modelData
                text: "QEMU " + modelData.version + (modelData.preferred ? "  " + qsTr("(default)") : "")
                description: modelData.path + "\n" + modelData.features.join(" · ")
                descriptionItem.wrapMode: Text.Wrap
            }
        }
        FormCard.FormTextDelegate {
            visible: (page.report.qemu || []).length > 1
            text: qsTr("Each machine starts with the QEMU that gives it the most of what it asks for.")
            textItem.wrapMode: Text.Wrap
            textItem.color: Kirigami.Theme.disabledTextColor
        }
    }

    FormCard.FormHeader {
        title: qsTr("GPUs")
    }
    FormCard.FormCard {
        Repeater {
            model: (HostState.devices.pci || []).filter(p => p.is_gpu)
            delegate: FormCard.FormTextDelegate {
                required property var modelData
                text: modelData.name
                description: [modelData.address, modelData.driver || "", modelData.vfio ? qsTr("ready to pass through") : (modelData.in_use ? qsTr("shows the host's screen") : "")].filter(s => s).join(" · ")
            }
        }
        Repeater {
            model: HostState.devices.render_nodes || []
            delegate: FormCard.FormTextDelegate {
                required property var modelData
                text: modelData.path
                description: modelData.usable ? qsTr("Render node (%1)").arg(modelData.name) : qsTr("Render node (%1), not open to this user").arg(modelData.name)
            }
        }
    }
}
