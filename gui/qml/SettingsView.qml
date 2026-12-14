import QtQuick
import QtQuick.Controls as Controls
import QtQuick.Layouts
import QtQuick.Dialogs
import org.kde.kirigami as Kirigami
import org.kde.kirigamiaddons.formcard as FormCard
import VirtualCube
import "Util.js" as Util

// A machine's settings. Every setting can be chosen whatever the host has: what the host
// lacks is said beside it, with a way to install it, and the machine starts without it
// meanwhile.
ColumnLayout {
    id: view

    property var details: null
    property bool active: false
    // The configuration as edited, before Apply.
    property var cfg: null
    property bool dirty: false
    property bool saving: false
    property bool restartNeeded: false
    readonly property string machineId: details ? details.config.id : ""

    signal saved()

    spacing: 0

    onDetailsChanged: {
        if (!details) return
        if (!dirty || !cfg || cfg.id !== details.config.id) {
            cfg = Util.deepCopy(details.config)
            dirty = false
        } else {
            // Disks and CDs change at once (not on Apply): take them as they are now.
            var c = Util.deepCopy(cfg)
            c.disks = Util.deepCopy(details.config.disks)
            c.cdroms = Util.deepCopy(details.config.cdroms)
            cfg = c
        }
    }

    function set(path, value) {
        if (!cfg || JSON.stringify(Util.at(cfg, path)) === JSON.stringify(value)) return
        cfg = Util.withValue(cfg, path, value)
        dirty = true
    }

    function get(path, fallback) {
        var v = cfg ? Util.at(cfg, path) : undefined
        return v === undefined || v === null ? fallback : v
    }

    function apply() {
        saving = true
        EngineClient.call("vm.update", { id: machineId, config: cfg }, function (r, e) {
            saving = false
            if (e) {
                errorMessage.text = e.message
                errorMessage.visible = true
                return
            }
            errorMessage.visible = false
            dirty = false
            restartNeeded = r.restart_required
            cfg = Util.deepCopy(r.machine.config)
            view.saved()
        })
    }

    function revert() {
        cfg = Util.deepCopy(details.config)
        dirty = false
        errorMessage.visible = false
    }

    // Calls a method that changes the machine at once, then reloads.
    function now(method, params) {
        params.id = machineId
        EngineClient.call(method, params, function (r, e) {
            if (e) applicationWindow().showPassiveNotification(e.message, "long")
            view.saved()
        })
    }

    function indexOf(options, value) {
        for (var i = 0; i < options.length; i++) {
            if (JSON.stringify(options[i].value) === JSON.stringify(value)) return i
        }
        return -1
    }

    function randomMac() {
        function hex() { return ("0" + Math.floor(Math.random() * 256).toString(16)).slice(-2) }
        return "52:54:00:" + hex() + ":" + hex() + ":" + hex()
    }

    readonly property var osOptions: [{ text: qsTr("Linux"), value: "linux" }, { text: qsTr("Windows"), value: "windows" }, { text: qsTr("Other"), value: "other" }]
    readonly property var busOptions: [{ text: qsTr("virtio (fastest)"), value: "virtio" }, { text: qsTr("NVMe (Windows installers)"), value: "nvme" }, { text: qsTr("SATA (any guest)"), value: "sata" }]
    readonly property var cacheOptions: [{ text: qsTr("None (direct, safe)"), value: "none" }, { text: qsTr("Write back"), value: "writeback" }, { text: qsTr("Unsafe (ignores flushes)"), value: "unsafe" }]
    readonly property var gpuOptions: [{ text: qsTr("Basic (2D, any guest)"), value: "basic" }, { text: qsTr("3D (virgl, Linux guests)"), value: "virtio3d" }, { text: qsTr("Passthrough (a host GPU)"), value: "passthrough" }]
    readonly property var displayOptions: [{ text: qsTr("In VirtualCUBE"), value: "integrated" }, { text: qsTr("In QEMU's own window"), value: "window" }, { text: qsTr("None"), value: "none" }]
    readonly property var audioOptions: [{ text: "PipeWire", value: "pipe-wire" }, { text: "PulseAudio", value: "pulse-audio" }, { text: "ALSA", value: "alsa" }]
    readonly property var hostmemOptions: [{ text: qsTr("None"), value: 0 }, { text: "1 GiB", value: 1024 }, { text: "2 GiB", value: 2048 }, { text: "4 GiB", value: 4096 }, { text: "8 GiB", value: 8192 }, { text: "16 GiB", value: 16384 }]
    readonly property var shmOptions: [16, 32, 64, 128, 256, 512, 1024].map(v => ({ text: v + " MiB", value: v }))

    Kirigami.InlineMessage {
        id: errorMessage
        Layout.fillWidth: true
        position: Kirigami.InlineMessage.Position.Header
        type: Kirigami.MessageType.Error
        showCloseButton: true
        visible: false
    }
    Kirigami.InlineMessage {
        Layout.fillWidth: true
        position: Kirigami.InlineMessage.Position.Header
        type: Kirigami.MessageType.Information
        visible: view.restartNeeded && view.active
        text: qsTr("Saved. The machine runs with its old settings until it is restarted.")
        showCloseButton: true
    }

    Controls.ScrollView {
        id: scroll
        Layout.fillWidth: true
        Layout.fillHeight: true
        contentWidth: availableWidth
        Controls.ScrollBar.horizontal.policy: Controls.ScrollBar.AlwaysOff

        ColumnLayout {
            width: scroll.availableWidth
            spacing: 0
            visible: view.cfg !== null

            // --- General ---
            FormCard.FormHeader {
                title: qsTr("General")
            }
            FormCard.FormCard {
                FormCard.FormTextFieldDelegate {
                    label: qsTr("Name")
                    text: view.get("name", "")
                    onTextEdited: view.set("name", text)
                }
                FormCard.FormDelegateSeparator {}
                FormCard.FormTextFieldDelegate {
                    label: qsTr("Description")
                    text: view.get("description", "")
                    placeholderText: qsTr("A note for yourself")
                    onTextEdited: view.set("description", text)
                }
                FormCard.FormDelegateSeparator {}
                FormCard.FormComboBoxDelegate {
                    text: qsTr("Operating system")
                    description: qsTr("Chooses devices its installer has drivers for.")
                    model: view.osOptions
                    textRole: "text"
                    valueRole: "value"
                    currentIndex: view.indexOf(view.osOptions, view.get("os", "linux"))
                    onActivated: index => view.set("os", view.osOptions[index].value)
                }
                FormCard.FormDelegateSeparator {}
                FormCard.FormSwitchDelegate {
                    text: qsTr("Start with the engine")
                    description: qsTr("When you log in (with the engine's user service enabled).")
                    checked: view.get("autostart", false)
                    onToggled: view.set("autostart", checked)
                }
            }

            // --- Processor and memory ---
            FormCard.FormHeader {
                title: qsTr("Processor and memory")
            }
            FormCard.FormCard {
                FormCard.FormSpinBoxDelegate {
                    label: qsTr("Virtual CPUs")
                    description: HostState.report.cpus ? qsTr("The host has %1.").arg(HostState.report.cpus) : ""
                    from: 1
                    to: 512
                    value: view.get("cpu.vcpus", 1)
                    onValueModified: {
                        view.set("cpu.vcpus", value)
                        if (value % view.get("cpu.threads", 1) !== 0) view.set("cpu.threads", 1)
                        if (view.get("cpu.pin", []).length > 0) view.set("cpu.pin", [])
                    }
                }
                FormCard.FormDelegateSeparator {}
                FormCard.FormSwitchDelegate {
                    text: qsTr("Two threads per core")
                    description: qsTr("Matches host cores pinned in pairs (SMT).")
                    enabled: view.get("cpu.vcpus", 1) % 2 === 0
                    checked: view.get("cpu.threads", 1) === 2
                    onToggled: view.set("cpu.threads", checked ? 2 : 1)
                }
                FormCard.FormDelegateSeparator {}
                FormCard.FormTextFieldDelegate {
                    label: qsTr("CPU model")
                    text: view.get("cpu.model", "host")
                    placeholderText: "host"
                    onTextEdited: view.set("cpu.model", text)
                }
                FormCard.FormDelegateSeparator {}
                FormCard.FormTextFieldDelegate {
                    label: qsTr("Pin to host CPUs")
                    text: view.get("cpu.pin", []).join(", ")
                    placeholderText: qsTr("None (one host CPU per virtual CPU, e.g. 2, 3, 4, 5)")
                    onEditingFinished: {
                        var list = text.split(/[ ,]+/).filter(s => s.length > 0).map(Number).filter(n => !isNaN(n))
                        view.set("cpu.pin", list)
                    }
                }
                FormCard.FormDelegateSeparator {}
                FormCard.FormSpinBoxDelegate {
                    label: qsTr("Memory (MiB)")
                    description: HostState.report.memory_mib ? qsTr("The host has %1.").arg(Util.mib(HostState.report.memory_mib)) : ""
                    from: 128
                    to: 16777216
                    stepSize: 512
                    value: view.get("memory.size_mib", 4096)
                    onValueModified: view.set("memory.size_mib", value)
                }
                FormCard.FormDelegateSeparator {}
                FormCard.FormSwitchDelegate {
                    text: qsTr("Huge pages")
                    description: qsTr("Faster memory; reserve them on the host first.")
                    checked: view.get("memory.hugepages", false)
                    onToggled: view.set("memory.hugepages", checked)
                }
                FormCard.FormSwitchDelegate {
                    text: qsTr("Allocate all memory at start")
                    checked: view.get("memory.prealloc", false)
                    onToggled: view.set("memory.prealloc", checked)
                }
                FormCard.FormSwitchDelegate {
                    text: qsTr("Give unused memory back to the host")
                    description: qsTr("Through a balloon device.")
                    checked: view.get("memory.balloon", true)
                    onToggled: view.set("memory.balloon", checked)
                }
            }

            // --- Firmware ---
            FormCard.FormHeader {
                title: qsTr("Firmware and security")
            }
            FormCard.FormCard {
                FormCard.FormComboBoxDelegate {
                    text: qsTr("Firmware")
                    model: [{ text: "UEFI", value: "uefi" }, { text: "BIOS", value: "bios" }]
                    textRole: "text"
                    valueRole: "value"
                    currentIndex: view.get("firmware.kind", "uefi") === "bios" ? 1 : 0
                    onActivated: index => {
                        view.set("firmware.kind", index === 1 ? "bios" : "uefi")
                        if (index === 1) view.set("firmware.secure_boot", false)
                    }
                }
                FixMessage {
                    capability: "uefi"
                    visible: view.get("firmware.kind", "uefi") === "uefi" && !HostState.has("uefi")
                }
                FormCard.FormDelegateSeparator {}
                FormCard.FormSwitchDelegate {
                    text: qsTr("Secure Boot")
                    description: view.get("os", "linux") === "windows"
                        ? qsTr("Windows 11's installer checks for it. Turn it off to install the guest tools: their driver is test-signed for now, and Windows loads it only with Secure Boot off and test signing on.")
                        : qsTr("Windows 11 needs it.")
                    enabled: view.get("firmware.kind", "uefi") === "uefi"
                    checked: view.get("firmware.secure_boot", false)
                    onToggled: view.set("firmware.secure_boot", checked)
                }
                FixMessage {
                    capability: "secure-boot"
                    visible: view.get("firmware.secure_boot", false) && !HostState.has("secure-boot")
                }
                FormCard.FormDelegateSeparator {}
                FormCard.FormSwitchDelegate {
                    text: qsTr("TPM 2.0")
                    description: qsTr("An emulated TPM; Windows 11 needs it.")
                    checked: view.get("firmware.tpm", false)
                    onToggled: view.set("firmware.tpm", checked)
                }
                FixMessage {
                    capability: "tpm"
                    visible: view.get("firmware.tpm", false) && !HostState.has("tpm")
                }
            }

            // --- Graphics ---
            FormCard.FormHeader {
                title: qsTr("Graphics and display")
            }
            FormCard.FormCard {
                FormCard.FormComboBoxDelegate {
                    text: qsTr("Graphics")
                    model: view.gpuOptions
                    textRole: "text"
                    valueRole: "value"
                    currentIndex: view.indexOf(view.gpuOptions, view.get("gpu.mode", "basic"))
                    onActivated: index => view.set("gpu.mode", view.gpuOptions[index].value)
                }
                FixMessage {
                    capability: "3d"
                    visible: view.get("gpu.mode", "basic") === "virtio3d" && !HostState.has("3d")
                }
                Kirigami.InlineMessage {
                    Layout.fillWidth: true
                    visible: view.get("gpu.mode", "basic") === "virtio3d" && view.get("os", "linux") === "windows"
                    type: Kirigami.MessageType.Information
                    text: qsTr("Windows has no driver for virtio-gpu's 3D: it shows the Basic display. Pass a GPU through for 3D in Windows.")
                }
                Kirigami.InlineMessage {
                    Layout.fillWidth: true
                    visible: view.get("gpu.mode", "basic") === "passthrough" && view.get("passthrough.pci", []).length === 0
                    type: Kirigami.MessageType.Warning
                    text: qsTr("Choose the GPU under PCI devices below.")
                }
                FormCard.FormDelegateSeparator { visible: view.get("gpu.mode", "basic") === "virtio3d" }
                FormCard.FormSwitchDelegate {
                    visible: view.get("gpu.mode", "basic") === "virtio3d"
                    text: qsTr("Vulkan (Venus)")
                    description: qsTr("Vulkan, and OpenGL and OpenCL on top of it, for Linux guests with Mesa.")
                    checked: view.get("gpu.venus", false)
                    onToggled: view.set("gpu.venus", checked)
                }
                FixMessage {
                    capability: "venus"
                    visible: view.get("gpu.mode", "basic") === "virtio3d" && view.get("gpu.venus", false) && HostState.has("3d") && !HostState.has("venus")
                }
                FormCard.FormComboBoxDelegate {
                    visible: view.get("gpu.mode", "basic") === "virtio3d"
                    text: qsTr("GPU memory for the guest")
                    description: qsTr("Host memory for blob resources (Venus needs some).")
                    model: view.hostmemOptions
                    textRole: "text"
                    valueRole: "value"
                    currentIndex: Math.max(0, view.indexOf(view.hostmemOptions, view.get("gpu.hostmem_mib", 4096)))
                    onActivated: index => view.set("gpu.hostmem_mib", view.hostmemOptions[index].value)
                }
                FormCard.FormComboBoxDelegate {
                    id: renderNode
                    visible: view.get("gpu.mode", "basic") === "virtio3d"
                    text: qsTr("Render on")
                    readonly property var options: [{ text: qsTr("Automatic"), value: null }].concat((HostState.devices.render_nodes || []).map(n => ({ text: n.name + " (" + n.path + ")", value: n.path })))
                    model: options
                    textRole: "text"
                    valueRole: "value"
                    currentIndex: Math.max(0, view.indexOf(options, view.get("gpu.render_node", null)))
                    onActivated: index => view.set("gpu.render_node", options[index].value)
                }
                FormCard.FormDelegateSeparator {}
                FormCard.FormComboBoxDelegate {
                    text: qsTr("Show the screen")
                    model: view.displayOptions
                    textRole: "text"
                    valueRole: "value"
                    currentIndex: view.indexOf(view.displayOptions, view.get("display.mode", "integrated"))
                    onActivated: index => view.set("display.mode", view.displayOptions[index].value)
                }
                FixMessage {
                    capability: "qemu-window"
                    visible: view.get("display.mode", "integrated") === "window" && !HostState.has("qemu-window")
                }
                FormCard.FormDelegateSeparator {}
                FormCard.AbstractFormDelegate {
                    background: null
                    contentItem: RowLayout {
                        Controls.Label {
                            Layout.fillWidth: true
                            text: qsTr("Resolution at start")
                        }
                        Controls.SpinBox {
                            from: 640
                            to: 16384
                            stepSize: 2
                            editable: true
                            value: view.get("display.width", 1920)
                            textFromValue: (v, locale) => String(v)
                            valueFromText: (t, locale) => parseInt(t)
                            onValueModified: view.set("display.width", value)
                        }
                        Controls.Label {
                            text: "×"
                        }
                        Controls.SpinBox {
                            from: 480
                            to: 16384
                            stepSize: 2
                            editable: true
                            value: view.get("display.height", 1080)
                            textFromValue: (v, locale) => String(v)
                            valueFromText: (t, locale) => parseInt(t)
                            onValueModified: view.set("display.height", value)
                        }
                    }
                }
            }

            // --- Storage ---
            FormCard.FormHeader {
                title: qsTr("Disks")
            }
            FormCard.FormCard {
                Repeater {
                    model: view.cfg ? view.cfg.disks : []
                    delegate: ColumnLayout {
                        id: diskRow
                        required property var modelData
                        required property int index
                        readonly property var info: view.details && view.details.disks[index] ? view.details.disks[index] : null
                        Layout.fillWidth: true
                        spacing: 0
                        FormCard.FormDelegateSeparator { visible: diskRow.index > 0 }
                        FormCard.FormTextDelegate {
                            text: qsTr("Disk %1").arg(diskRow.index + 1) + (diskRow.info ? " · " + Util.bytes(diskRow.info.virtual_size) : "")
                            description: String(diskRow.modelData.path)
                            descriptionItem.elide: Text.ElideMiddle
                            trailing: RowLayout {
                                Controls.Button {
                                    icon.name: "zoom-in"
                                    text: qsTr("Grow…")
                                    onClicked: {
                                        growDialog.index = diskRow.index
                                        growDialog.size = diskRow.info ? Math.ceil(diskRow.info.virtual_size / 1073741824) : 64
                                        growDialog.open()
                                    }
                                }
                                Controls.Button {
                                    icon.name: "list-remove"
                                    text: qsTr("Remove…")
                                    enabled: !view.active
                                    onClicked: {
                                        removeDiskDialog.index = diskRow.index
                                        removeDiskDialog.open()
                                    }
                                }
                            }
                        }
                        FormCard.FormComboBoxDelegate {
                            text: qsTr("Connected as")
                            model: view.busOptions
                            textRole: "text"
                            valueRole: "value"
                            currentIndex: view.indexOf(view.busOptions, diskRow.modelData.bus || "virtio")
                            onActivated: idx => view.set("disks." + diskRow.index + ".bus", view.busOptions[idx].value)
                        }
                        FormCard.FormComboBoxDelegate {
                            text: qsTr("Cache")
                            model: view.cacheOptions
                            textRole: "text"
                            valueRole: "value"
                            currentIndex: view.indexOf(view.cacheOptions, diskRow.modelData.cache || "none")
                            onActivated: idx => view.set("disks." + diskRow.index + ".cache", view.cacheOptions[idx].value)
                        }
                        FormCard.FormSwitchDelegate {
                            text: qsTr("Pass discards through (TRIM)")
                            checked: diskRow.modelData.discard !== false
                            onToggled: view.set("disks." + diskRow.index + ".discard", checked)
                        }
                        FormCard.FormSwitchDelegate {
                            text: qsTr("Read only")
                            checked: !!diskRow.modelData.readonly
                            onToggled: view.set("disks." + diskRow.index + ".readonly", checked)
                        }
                    }
                }
                FormCard.FormDelegateSeparator { visible: view.cfg && view.cfg.disks.length > 0 }
                FormCard.FormButtonDelegate {
                    icon.name: "list-add"
                    text: qsTr("Add a disk…")
                    enabled: !view.active
                    description: view.active ? qsTr("Shut the machine down to add disks.") : ""
                    onClicked: addDiskDialog.open()
                }
            }

            FormCard.FormHeader {
                title: qsTr("CD and DVD drives")
            }
            FormCard.FormCard {
                Repeater {
                    model: view.cfg ? view.cfg.cdroms : []
                    delegate: ColumnLayout {
                        id: cdRow
                        required property var modelData
                        required property int index
                        Layout.fillWidth: true
                        spacing: 0
                        FormCard.FormDelegateSeparator { visible: cdRow.index > 0 }
                        FormCard.FormTextDelegate {
                            text: Util.fileName(cdRow.modelData)
                            description: String(cdRow.modelData)
                            descriptionItem.elide: Text.ElideMiddle
                            trailing: RowLayout {
                                Controls.Button {
                                    icon.name: "document-open"
                                    text: qsTr("Change…")
                                    onClicked: {
                                        isoDialog.index = cdRow.index
                                        isoDialog.open()
                                    }
                                }
                                Controls.Button {
                                    icon.name: "media-eject"
                                    text: view.active ? qsTr("Eject") : qsTr("Remove")
                                    onClicked: view.now("vm.media", { index: cdRow.index, path: null })
                                }
                            }
                        }
                    }
                }
                FormCard.FormDelegateSeparator { visible: view.cfg && view.cfg.cdroms.length > 0 }
                FormCard.FormButtonDelegate {
                    icon.name: "media-optical"
                    text: qsTr("Add an ISO…")
                    enabled: !view.active
                    onClicked: {
                        isoDialog.index = view.cfg.cdroms.length
                        isoDialog.open()
                    }
                }
            }

            // --- Network ---
            FormCard.FormHeader {
                title: qsTr("Network")
            }
            FormCard.FormCard {
                Repeater {
                    model: view.cfg ? view.cfg.network : []
                    delegate: ColumnLayout {
                        id: nicRow
                        required property var modelData
                        required property int index
                        readonly property string mode: modelData.mode ? modelData.mode.type : "user"
                        readonly property var modeOptions: [{ text: qsTr("User (NAT, no setup)"), value: "user" }, { text: qsTr("Bridge"), value: "bridge" }, { text: qsTr("Tap device"), value: "tap" }]
                        Layout.fillWidth: true
                        spacing: 0
                        FormCard.FormDelegateSeparator { visible: nicRow.index > 0 }
                        FormCard.FormComboBoxDelegate {
                            text: qsTr("Adapter %1").arg(nicRow.index + 1)
                            description: nicRow.modelData.mac
                            model: nicRow.modeOptions
                            textRole: "text"
                            valueRole: "value"
                            currentIndex: view.indexOf(nicRow.modeOptions, nicRow.mode)
                            onActivated: idx => {
                                var v = nicRow.modeOptions[idx].value
                                var m = v === "bridge" ? { type: "bridge", bridge: (HostState.devices.bridges || [])[0] || "virbr0" } : v === "tap" ? { type: "tap", ifname: (HostState.devices.taps || [])[0] || "tap0" } : { type: "user" }
                                view.set("network." + nicRow.index + ".mode", m)
                            }
                        }
                        FixMessage {
                            capability: "network"
                            visible: nicRow.mode === "user" && !HostState.has("network")
                        }
                        FormCard.FormTextFieldDelegate {
                            visible: nicRow.mode === "bridge"
                            label: qsTr("Bridge")
                            text: nicRow.modelData.mode && nicRow.modelData.mode.bridge ? nicRow.modelData.mode.bridge : ""
                            placeholderText: (HostState.devices.bridges || []).join(", ") || "virbr0"
                            onTextEdited: view.set("network." + nicRow.index + ".mode", { type: "bridge", bridge: text })
                        }
                        FormCard.FormTextFieldDelegate {
                            visible: nicRow.mode === "tap"
                            label: qsTr("Tap device")
                            text: nicRow.modelData.mode && nicRow.modelData.mode.ifname ? nicRow.modelData.mode.ifname : ""
                            placeholderText: (HostState.devices.taps || []).join(", ") || "tap0"
                            onTextEdited: view.set("network." + nicRow.index + ".mode", { type: "tap", ifname: text })
                        }
                        FormCard.FormComboBoxDelegate {
                            text: qsTr("Model")
                            readonly property var options: [{ text: qsTr("virtio (fastest)"), value: "virtio" }, { text: qsTr("Intel e1000e (Windows installers)"), value: "e1000e" }]
                            model: options
                            textRole: "text"
                            valueRole: "value"
                            currentIndex: view.indexOf(options, nicRow.modelData.model || "virtio")
                            onActivated: idx => view.set("network." + nicRow.index + ".model", options[idx].value)
                        }
                        FormCard.FormButtonDelegate {
                            icon.name: "list-remove"
                            text: qsTr("Remove this adapter")
                            onClicked: {
                                var list = Util.deepCopy(view.cfg.network)
                                list.splice(nicRow.index, 1)
                                view.set("network", list)
                            }
                        }
                    }
                }
                FormCard.FormDelegateSeparator { visible: view.cfg && view.cfg.network.length > 0 }
                FormCard.FormButtonDelegate {
                    icon.name: "list-add"
                    text: qsTr("Add a network adapter")
                    onClicked: {
                        var list = Util.deepCopy(view.cfg.network)
                        list.push({ mode: { type: "user" }, model: "virtio", mac: view.randomMac(), queues: 0 })
                        view.set("network", list)
                    }
                }
            }

            // --- Sound ---
            FormCard.FormHeader {
                title: qsTr("Sound")
            }
            FormCard.FormCard {
                FormCard.FormSwitchDelegate {
                    text: qsTr("Sound")
                    checked: view.get("audio.enabled", true)
                    onToggled: view.set("audio.enabled", checked)
                }
                FixMessage {
                    capability: "sound"
                    visible: view.get("audio.enabled", true) && !HostState.has("sound")
                }
                FormCard.FormComboBoxDelegate {
                    visible: view.get("audio.enabled", true)
                    text: qsTr("Play through")
                    model: view.audioOptions
                    textRole: "text"
                    valueRole: "value"
                    currentIndex: Math.max(0, view.indexOf(view.audioOptions, view.get("audio.backend", "pipe-wire")))
                    onActivated: index => view.set("audio.backend", view.audioOptions[index].value)
                }
                FormCard.FormSwitchDelegate {
                    visible: view.get("audio.enabled", true)
                    text: qsTr("Microphone")
                    description: qsTr("Give the guest the host's microphone.")
                    checked: view.get("audio.microphone", false)
                    onToggled: view.set("audio.microphone", checked)
                }
            }

            // --- USB ---
            FormCard.FormHeader {
                title: qsTr("USB devices")
            }
            FormCard.FormCard {
                FormCard.FormTextDelegate {
                    visible: (HostState.devices.usb || []).length === 0
                    text: qsTr("No USB devices found.")
                }
                Repeater {
                    model: HostState.devices.usb || []
                    delegate: FormCard.FormCheckDelegate {
                        id: usbRow
                        required property var modelData
                        readonly property bool plugged: view.details && view.details.runtime ? view.details.runtime.usb.indexOf(modelData.id) >= 0 : false
                        text: modelData.name
                        description: modelData.id + (plugged ? " · " + qsTr("plugged in now") : "")
                        checked: view.get("passthrough.usb", []).some(u => u.id === modelData.id)
                        onToggled: {
                            var list = Util.deepCopy(view.get("passthrough.usb", [])).filter(u => u.id !== modelData.id)
                            if (checked) list.push({ id: modelData.id, port: null, label: modelData.name })
                            view.set("passthrough.usb", list)
                        }
                        trailing: Controls.Button {
                            visible: view.active
                            text: usbRow.plugged ? qsTr("Unplug") : qsTr("Plug in now")
                            onClicked: view.now(usbRow.plugged ? "vm.usb.detach" : "vm.usb.attach", { device: usbRow.modelData.id })
                        }
                    }
                }
                FormCard.FormButtonDelegate {
                    icon.name: "view-refresh"
                    text: qsTr("Look again")
                    onClicked: HostState.loadDevices()
                }
            }

            // --- PCI ---
            FormCard.FormHeader {
                title: qsTr("PCI devices (passthrough)")
            }
            FormCard.FormCard {
                FixMessage {
                    capability: "passthrough"
                }
                FormCard.FormSwitchDelegate {
                    id: allPci
                    text: qsTr("Show every device")
                    description: qsTr("Only GPUs and devices chosen are listed otherwise.")
                }
                Repeater {
                    model: (HostState.devices.pci || []).filter(p => allPci.checked || p.is_gpu || view.get("passthrough.pci", []).some(x => x.address === p.address))
                    delegate: ColumnLayout {
                        id: pciRow
                        required property var modelData
                        readonly property bool chosen: view.get("passthrough.pci", []).some(x => x.address === modelData.address)
                        Layout.fillWidth: true
                        spacing: 0
                        FormCard.FormCheckDelegate {
                            text: pciRow.modelData.name
                            description: {
                                var parts = [pciRow.modelData.address]
                                if (pciRow.modelData.iommu_group !== null && pciRow.modelData.iommu_group !== undefined) parts.push(qsTr("IOMMU group %1").arg(pciRow.modelData.iommu_group))
                                if (pciRow.modelData.driver) parts.push(pciRow.modelData.driver)
                                if (pciRow.modelData.in_use) parts.push(qsTr("the host uses it"))
                                return parts.join(" · ")
                            }
                            checked: pciRow.chosen
                            onToggled: {
                                var list = Util.deepCopy(view.get("passthrough.pci", [])).filter(x => x.address !== pciRow.modelData.address)
                                if (checked) list.push({ address: pciRow.modelData.address, rom: null, primary: false })
                                view.set("passthrough.pci", list)
                                if (checked && pciRow.modelData.is_gpu) view.set("gpu.mode", "passthrough")
                            }
                        }
                        Kirigami.InlineMessage {
                            Layout.fillWidth: true
                            visible: pciRow.chosen && pciRow.modelData.in_use
                            type: Kirigami.MessageType.Warning
                            text: qsTr("The host is using this device (its screen or disks): while the machine runs, the host goes without it.")
                        }
                        FormCard.FormSwitchDelegate {
                            visible: pciRow.chosen && pciRow.modelData.is_gpu
                            text: qsTr("Primary display adapter")
                            description: qsTr("For GPUs that must show the firmware's screens.")
                            checked: view.get("passthrough.pci", []).some(x => x.address === pciRow.modelData.address && x.primary)
                            onToggled: {
                                var list = Util.deepCopy(view.get("passthrough.pci", []))
                                list.forEach(x => { if (x.address === pciRow.modelData.address) x.primary = checked })
                                view.set("passthrough.pci", list)
                            }
                        }
                    }
                }
            }

            // --- Camera ---
            FormCard.FormHeader {
                title: qsTr("Camera")
            }
            FormCard.FormCard {
                FormCard.FormComboBoxDelegate {
                    text: qsTr("Host camera for the guest")
                    description: qsTr("Through the guest agent (Linux guests). For Windows, pass the camera through as a USB device.")
                    readonly property var options: [{ text: qsTr("None"), value: null }].concat((HostState.devices.cameras || []).map(c => ({ text: c.name, value: c.path })))
                    model: options
                    textRole: "text"
                    valueRole: "value"
                    currentIndex: Math.max(0, view.indexOf(options, view.get("camera.device", null)))
                    onActivated: index => {
                        view.set("camera.device", options[index].value)
                        if (options[index].value && !view.get("camera.width", 0)) {
                            view.set("camera.width", 1280)
                            view.set("camera.height", 720)
                            view.set("camera.fps", 30)
                        }
                    }
                }
            }

            // --- Guest agent ---
            FormCard.FormHeader {
                title: qsTr("Guest integration")
            }
            FormCard.FormCard {
                FormCard.FormSwitchDelegate {
                    text: qsTr("CUBE device")
                    description: qsTr("How the guest tools talk to VirtualCUBE.")
                    checked: view.get("cube.enabled", true)
                    onToggled: view.set("cube.enabled", checked)
                }
                FixMessage {
                    capability: "cube"
                    visible: view.get("cube.enabled", true) && !HostState.has("cube")
                }
                FormCard.FormSwitchDelegate {
                    visible: view.get("cube.enabled", true)
                    text: qsTr("Share the clipboard")
                    checked: view.get("cube.clipboard", true)
                    onToggled: view.set("cube.clipboard", checked)
                }
                FormCard.FormSwitchDelegate {
                    visible: view.get("cube.enabled", true)
                    text: qsTr("Fit the guest's screen to the window")
                    checked: view.get("cube.auto_resize", true)
                    onToggled: view.set("cube.auto_resize", checked)
                }
                FormCard.FormSwitchDelegate {
                    visible: view.get("cube.enabled", true)
                    text: qsTr("Keep the guest's clock right")
                    checked: view.get("cube.time_sync", true)
                    onToggled: view.set("cube.time_sync", checked)
                }
                FormCard.FormSwitchDelegate {
                    visible: view.get("cube.enabled", true)
                    text: qsTr("Attach the Guest Tools CD")
                    checked: view.get("cube.tools_iso", true)
                    onToggled: view.set("cube.tools_iso", checked)
                }
                FormCard.FormComboBoxDelegate {
                    visible: view.get("cube.enabled", true)
                    text: qsTr("Shared memory")
                    description: qsTr("More for captured screens of passed-through GPUs at high resolutions.")
                    model: view.shmOptions
                    textRole: "text"
                    valueRole: "value"
                    currentIndex: Math.max(0, view.indexOf(view.shmOptions, view.get("cube.shm_mib", 128)))
                    onActivated: index => view.set("cube.shm_mib", view.shmOptions[index].value)
                }
            }

            // --- VR ---
            FormCard.FormHeader {
                title: qsTr("VR")
            }
            FormCard.FormCard {
                FormCard.FormSwitchDelegate {
                    text: qsTr("Pass VR headsets through")
                    description: qsTr("Headsets and controllers plugged into the host go to the guest's own VR runtime. Pass the headset's GPU through too.")
                    checked: view.get("vr.passthrough", false)
                    onToggled: view.set("vr.passthrough", checked)
                }
                FormCard.FormSwitchDelegate {
                    text: qsTr("Show the screen in the host's headset")
                    description: HostState.report.xr_runtime ? qsTr("Through %1.").arg(HostState.report.xr_runtime) : qsTr("Needs an OpenXR runtime (Monado, SteamVR, WiVRn…).")
                    checked: view.get("vr.show_in_headset", false)
                    onToggled: view.set("vr.show_in_headset", checked)
                }
            }

            // --- Advanced ---
            FormCard.FormHeader {
                title: qsTr("Advanced")
            }
            FormCard.FormCard {
                FormCard.FormComboBoxDelegate {
                    text: qsTr("QEMU")
                    description: qsTr("Automatic picks, for each start, the QEMU on this host that gives the machine the most.")
                    readonly property var options: [{ text: qsTr("Automatic"), value: null }].concat((HostState.report.qemu || []).map(q => ({ text: q.version + " — " + q.path, value: q.path })))
                    model: options
                    textRole: "text"
                    valueRole: "value"
                    currentIndex: Math.max(0, view.indexOf(options, view.get("advanced.qemu", null)))
                    onActivated: index => view.set("advanced.qemu", options[index].value)
                }
                FormCard.FormDelegateSeparator {}
                FormCard.FormTextFieldDelegate {
                    label: qsTr("Extra QEMU arguments")
                    text: view.get("advanced.extra_args", []).join(" ")
                    placeholderText: "-device pvpanic"
                    onEditingFinished: view.set("advanced.extra_args", text.split(/\s+/).filter(s => s.length > 0))
                }
                FormCard.FormDelegateSeparator {}
                FormCard.FormButtonDelegate {
                    icon.name: "utilities-terminal"
                    text: qsTr("Show the QEMU command line")
                    onClicked: {
                        EngineClient.call("vm.command_line", { id: view.machineId }, function (r, e) {
                            cmdDialog.text = e ? e.message : r.args.map(a => /^[\w\-=.\/:,+@%]+$/.test(a) ? a : "'" + a.replace(/'/g, "'\\''") + "'").join(" ")
                            cmdDialog.open()
                        })
                    }
                }
                FormCard.FormTextDelegate {
                    text: qsTr("Folder")
                    description: view.details ? view.details.dir : ""
                    descriptionItem.elide: Text.ElideMiddle
                }
            }

            Item {
                Layout.preferredHeight: Kirigami.Units.gridUnit * 2
            }
        }
    }

    // Apply and revert, while there is something to apply.
    Controls.ToolBar {
        Layout.fillWidth: true
        visible: view.dirty
        position: Controls.ToolBar.Footer
        RowLayout {
            anchors.fill: parent
            Controls.Label {
                Layout.fillWidth: true
                text: view.active ? qsTr("Changes apply at the machine's next start.") : qsTr("Unsaved changes")
                elide: Text.ElideRight
            }
            Controls.Button {
                text: qsTr("Revert")
                icon.name: "edit-undo"
                onClicked: view.revert()
            }
            Controls.Button {
                text: qsTr("Apply")
                icon.name: "dialog-ok-apply"
                highlighted: true
                enabled: !view.saving
                onClicked: view.apply()
            }
        }
    }

    FileDialog {
        id: isoDialog
        property int index: 0
        title: qsTr("Choose an ISO")
        nameFilters: [qsTr("Disc images (*.iso *.img)"), qsTr("All files (*)")]
        onAccepted: view.now("vm.media", { index: index, path: EngineClient.toLocalFile(selectedFile) })
    }

    Kirigami.PromptDialog {
        id: addDiskDialog
        title: qsTr("Add a disk")
        standardButtons: Kirigami.Dialog.Cancel
        ColumnLayout {
            RowLayout {
                Controls.Label {
                    text: qsTr("Size")
                }
                Controls.SpinBox {
                    id: newDiskSize
                    from: 1
                    to: 65536
                    value: 64
                    editable: true
                }
                Controls.Label {
                    text: "GiB"
                }
            }
            Controls.Label {
                text: qsTr("The image grows as the guest writes to it.")
                color: Kirigami.Theme.disabledTextColor
            }
        }
        customFooterActions: [
            Kirigami.Action {
                text: qsTr("Use an existing image…")
                icon.name: "document-open"
                onTriggered: {
                    addDiskDialog.close()
                    existingDialog.open()
                }
            },
            Kirigami.Action {
                text: qsTr("Add")
                icon.name: "list-add"
                onTriggered: {
                    addDiskDialog.close()
                    view.now("vm.disk.add", { size_gib: newDiskSize.value })
                }
            }
        ]
    }

    FileDialog {
        id: existingDialog
        title: qsTr("Choose a disk image")
        nameFilters: [qsTr("Disk images (*.qcow2 *.img *.raw)"), qsTr("All files (*)")]
        onAccepted: view.now("vm.disk.add", { existing: EngineClient.toLocalFile(selectedFile) })
    }

    Kirigami.PromptDialog {
        id: growDialog
        property int index: 0
        property int size: 64
        title: qsTr("Grow disk %1").arg(index + 1)
        subtitle: qsTr("Then grow the partition in the guest to use the space. A disk cannot shrink.")
        standardButtons: Kirigami.Dialog.Cancel
        RowLayout {
            Controls.SpinBox {
                id: growSize
                from: growDialog.size
                to: 65536
                value: growDialog.size
                editable: true
            }
            Controls.Label {
                text: "GiB"
            }
        }
        customFooterActions: Kirigami.Action {
            text: qsTr("Grow")
            icon.name: "zoom-in"
            onTriggered: {
                growDialog.close()
                view.now("vm.disk.resize", { index: growDialog.index, size_gib: growSize.value })
            }
        }
    }

    Kirigami.PromptDialog {
        id: removeDiskDialog
        property int index: 0
        title: qsTr("Remove disk %1?").arg(index + 1)
        standardButtons: Kirigami.Dialog.Cancel
        Controls.CheckBox {
            id: deleteImage
            text: qsTr("Delete its image too")
            checked: false
        }
        customFooterActions: Kirigami.Action {
            text: qsTr("Remove")
            icon.name: "list-remove"
            onTriggered: {
                removeDiskDialog.close()
                view.now("vm.disk.remove", { index: removeDiskDialog.index, delete_file: deleteImage.checked })
            }
        }
    }

    Kirigami.Dialog {
        id: cmdDialog
        property string text
        title: qsTr("QEMU command line")
        standardButtons: Kirigami.Dialog.Close
        preferredWidth: Kirigami.Units.gridUnit * 40
        Controls.TextArea {
            readOnly: true
            wrapMode: TextEdit.WrapAnywhere
            font.family: "monospace"
            text: cmdDialog.text
        }
        customFooterActions: Kirigami.Action {
            text: qsTr("Copy")
            icon.name: "edit-copy"
            onTriggered: EngineClient.copyText(cmdDialog.text)
        }
    }
}
