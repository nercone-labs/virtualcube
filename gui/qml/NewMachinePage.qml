import QtQuick
import QtQuick.Controls as Controls
import QtQuick.Layouts
import QtQuick.Dialogs
import org.kde.kirigami as Kirigami
import org.kde.kirigamiaddons.formcard as FormCard
import VirtualCube
import "Util.js" as Util

// Making a machine: a name, a system, an installer, and how much of the host it gets.
FormCard.FormCardPage {
    id: page

    signal created(string id)
    signal cancelled()

    title: qsTr("New Machine")

    property string os: "linux"
    property string iso: ""
    property string existing: ""
    property bool creating: false
    readonly property int hostCpus: HostState.report.cpus || 4
    readonly property int hostMemory: HostState.report.memory_mib || 8192

    // As the engine chooses: half the CPUs (2 to 8), a quarter of the memory.
    function defaultCpus() {
        return Math.min(hostCpus, Math.max(2, Math.min(8, Math.floor(hostCpus / 2))))
    }
    function defaultMemoryGib() {
        var min = os === "windows" ? 4 : 2
        return Math.max(min, Math.min(16, Math.floor(hostMemory / 4 / 1024)))
    }

    // The name a system's ISO suggests: "Fedora-Workstation-Live-43.iso" → "Fedora Workstation Live 43".
    function nameFromIso(path) {
        var n = Util.fileName(path).replace(/\.(iso|img)$/i, "").replace(/[_\-.]+/g, " ").trim()
        return n.length > 40 ? n.substring(0, 40) : n
    }

    function create() {
        creating = true
        error.visible = false
        var p = {
            name: name.text.trim(),
            os: page.os,
            vcpus: cpus.value,
            memory_mib: memory.value * 1024,
            disk_gib: existingSwitch.checked ? 0 : disk.value,
            iso: page.iso || null,
            existing_disk: existingSwitch.checked && page.existing ? page.existing : null,
            copy_disk: copyExisting.checked,
            secure_boot: page.os === "windows" ? secureBoot.checked : null,
            start: startNow.checked
        }
        EngineClient.call("vm.create", p, function (r, e) {
            creating = false
            if (e) {
                error.text = e.message
                error.visible = true
                return
            }
            page.created(r.config.id)
        })
    }

    actions: [
        Kirigami.Action {
            text: qsTr("Cancel")
            icon.name: "dialog-cancel"
            onTriggered: page.cancelled()
        }
    ]

    Kirigami.InlineMessage {
        id: error
        Layout.fillWidth: true
        Layout.maximumWidth: Kirigami.Units.gridUnit * 30
        Layout.alignment: Qt.AlignHCenter
        Layout.topMargin: Kirigami.Units.largeSpacing
        type: Kirigami.MessageType.Error
        visible: false
    }

    FormCard.FormHeader {
        title: qsTr("System")
    }
    FormCard.FormCard {
        FormCard.FormButtonDelegate {
            icon.name: "media-optical"
            text: page.iso ? Util.fileName(page.iso) : qsTr("Choose an installer ISO…")
            description: page.iso ? page.iso : qsTr("Optional: you can add one later.")
            onClicked: isoDialog.open()
        }
        FormCard.FormDelegateSeparator {}
        FormCard.FormTextFieldDelegate {
            id: name
            label: qsTr("Name")
            placeholderText: qsTr("My machine")
        }
        FormCard.FormDelegateSeparator {}
        FormCard.FormRadioDelegate {
            text: qsTr("Linux")
            description: qsTr("Fast virtio devices, 3D graphics.")
            checked: page.os === "linux"
            onToggled: if (checked) page.os = "linux"
        }
        FormCard.FormRadioDelegate {
            text: qsTr("Windows")
            description: qsTr("Devices its installer has drivers for, Secure Boot and a TPM for Windows 11, Hyper-V enlightenments.")
            checked: page.os === "windows"
            onToggled: if (checked) page.os = "windows"
        }
        FormCard.FormRadioDelegate {
            text: qsTr("Other")
            description: qsTr("Devices every system can use.")
            checked: page.os === "other"
            onToggled: if (checked) page.os = "other"
        }
    }

    FormCard.FormHeader {
        title: qsTr("Hardware")
    }
    FormCard.FormCard {
        FormCard.FormSpinBoxDelegate {
            id: cpus
            label: qsTr("Virtual CPUs")
            description: qsTr("The host has %1.").arg(page.hostCpus)
            from: 1
            to: 512
            value: page.defaultCpus()
        }
        FormCard.FormDelegateSeparator {}
        FormCard.FormSpinBoxDelegate {
            id: memory
            label: qsTr("Memory (GiB)")
            description: qsTr("The host has %1.").arg(Util.mib(page.hostMemory))
            from: 1
            to: 16384
            value: page.defaultMemoryGib()
        }
        FormCard.FormDelegateSeparator {}
        FormCard.FormSwitchDelegate {
            id: existingSwitch
            text: qsTr("Use an existing disk image")
        }
        FormCard.FormSpinBoxDelegate {
            id: disk
            visible: !existingSwitch.checked
            label: qsTr("Disk (GiB)")
            description: qsTr("It takes only the space the guest uses. 0 for no disk.")
            from: 0
            to: 65536
            value: page.os === "windows" ? 128 : 64
        }
        FormCard.FormButtonDelegate {
            visible: existingSwitch.checked
            icon.name: "drive-harddisk"
            text: page.existing ? Util.fileName(page.existing) : qsTr("Choose a disk image…")
            description: page.existing
            onClicked: diskDialog.open()
        }
        FormCard.FormSwitchDelegate {
            id: copyExisting
            visible: existingSwitch.checked
            text: qsTr("Copy it into the machine")
            description: qsTr("Else the machine uses it where it is.")
        }
    }

    FormCard.FormHeader {
        title: qsTr("Before you start")
    }
    FormCard.FormCard {
        FixMessage {
            capability: page.os === "windows" ? "tpm" : "3d"
        }
        FormCard.FormTextDelegate {
            visible: page.os === "windows"
            text: qsTr("Windows needs drivers for virtio devices")
            description: qsTr("Its installer finds the disk (NVMe) and network (e1000e) VirtualCUBE gives it. Install the guest tools afterwards, from the CD in the machine.")
            textItem.wrapMode: Text.Wrap
            descriptionItem.wrapMode: Text.Wrap
        }
        FormCard.FormDelegateSeparator {
            visible: page.os === "windows"
        }
        FormCard.FormSwitchDelegate {
            id: secureBoot
            visible: page.os === "windows"
            text: qsTr("Secure Boot")
            description: qsTr("The guest tools' driver is test-signed for now: Windows loads it only with Secure Boot off and test signing on (bcdedit /set testsigning on). Windows 11's installer checks for Secure Boot; if it refuses to go on, leave this on and turn Secure Boot off in the machine's settings once Windows is installed, before the guest tools.")
            checked: true
        }
        FormCard.FormSwitchDelegate {
            id: startNow
            text: qsTr("Start it when it is made")
            checked: true
        }
        FormCard.FormButtonDelegate {
            icon.name: "list-add"
            text: page.creating ? qsTr("Creating…") : qsTr("Create")
            enabled: !page.creating && name.text.trim().length > 0 && (!existingSwitch.checked || page.existing.length > 0)
            onClicked: page.create()
        }
    }

    FileDialog {
        id: isoDialog
        title: qsTr("Choose an installer ISO")
        nameFilters: [qsTr("Disc images (*.iso *.img)"), qsTr("All files (*)")]
        onAccepted: {
            page.iso = EngineClient.toLocalFile(selectedFile)
            if (!name.text) name.text = page.nameFromIso(page.iso)
            if (/win/i.test(Util.fileName(page.iso))) page.os = "windows"
        }
    }

    FileDialog {
        id: diskDialog
        title: qsTr("Choose a disk image")
        nameFilters: [qsTr("Disk images (*.qcow2 *.img *.raw)"), qsTr("All files (*)")]
        onAccepted: {
            page.existing = EngineClient.toLocalFile(selectedFile)
            if (!name.text) name.text = page.nameFromIso(page.existing)
        }
    }
}
