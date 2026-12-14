import QtQuick
import QtQuick.Controls as Controls
import QtQuick.Layouts
import QtQuick.Dialogs
import org.kde.kirigami as Kirigami
import VirtualCube
import "Util.js" as Util

// One machine: its screen, an overview, its settings, snapshots and log.
Kirigami.Page {
    id: page

    property string machineId
    // vm.get's answer: summary, config, dir, disks, runtime.
    property var details: null
    // Bumped whenever the library changes, so the summary is read again.
    property int revision: 0
    readonly property var summary: revision, MachineModel.get(machineId)
    readonly property string state: summary.state || "stopped"
    readonly property bool active: Util.active(state)
    readonly property bool busy: state === "starting" || state === "stopping"
    property string pending: ""

    signal deleted()
    signal openHost()
    signal detach(string id)

    title: summary.name || ""
    padding: 0

    function reload() {
        EngineClient.call("vm.get", { id: machineId }, function (r, e) {
            if (!e) page.details = r
        })
    }

    // Calls `method` on this machine and says what went wrong, if anything.
    function act(method, params, done) {
        var p = params || {}
        p.id = machineId
        page.pending = method
        EngineClient.call(method, p, function (r, e) {
            page.pending = ""
            if (e) applicationWindow().showPassiveNotification(e.message, "long")
            if (done) done(r, e)
        })
    }

    function start() {
        act("vm.start", {}, function (r, e) {
            if (!e && summary.has_display) tabs.currentIndex = 0
        })
    }

    Component.onCompleted: {
        reload()
        tabs.currentIndex = active ? 0 : 1
    }
    onMachineIdChanged: reload()

    Connections {
        target: MachineModel
        function onMachineChanged(id) {
            page.revision++
            if (id === page.machineId) page.reload()
        }
        function onDataChanged() {
            page.revision++
        }
    }

    actions: [
        Kirigami.Action {
            text: qsTr("Start")
            icon.name: "media-playback-start"
            visible: !page.active
            enabled: page.state === "stopped" && !page.summary.config_error
            onTriggered: page.start()
        },
        Kirigami.Action {
            text: qsTr("Shut Down")
            icon.name: "system-shutdown"
            visible: page.active
            enabled: page.state !== "stopping"
            tooltip: qsTr("Ask the guest to shut down")
            onTriggered: page.act("vm.stop", { mode: "shutdown" })
        },
        Kirigami.Action {
            text: page.state === "paused" ? qsTr("Resume") : qsTr("Pause")
            icon.name: page.state === "paused" ? "media-playback-start" : "media-playback-pause"
            visible: page.active
            displayHint: Kirigami.DisplayHint.IconOnly
            onTriggered: page.act(page.state === "paused" ? "vm.resume" : "vm.pause")
        },
        Kirigami.Action {
            text: qsTr("Restart")
            icon.name: "system-reboot"
            visible: page.active
            displayHint: Kirigami.DisplayHint.AlwaysHide
            onTriggered: page.act("vm.reboot")
        },
        Kirigami.Action {
            text: qsTr("Reset")
            icon.name: "view-refresh"
            visible: page.active
            displayHint: Kirigami.DisplayHint.AlwaysHide
            onTriggered: page.act("vm.reset")
        },
        Kirigami.Action {
            text: qsTr("Turn Off")
            icon.name: "process-stop"
            visible: page.active
            displayHint: Kirigami.DisplayHint.AlwaysHide
            tooltip: qsTr("Turn it off at once, like pulling the plug")
            onTriggered: page.act("vm.stop", { mode: "power_off" })
        },
        Kirigami.Action {
            separator: true
            displayHint: Kirigami.DisplayHint.AlwaysHide
        },
        Kirigami.Action {
            text: qsTr("Open in a Window")
            icon.name: "window-new"
            visible: page.active && page.summary.has_display
            displayHint: Kirigami.DisplayHint.AlwaysHide
            onTriggered: page.detach(page.machineId)
        },
        Kirigami.Action {
            text: qsTr("Duplicate…")
            icon.name: "edit-copy"
            enabled: !page.active
            displayHint: Kirigami.DisplayHint.AlwaysHide
            onTriggered: cloneDialog.open()
        },
        Kirigami.Action {
            text: qsTr("Delete…")
            icon.name: "edit-delete"
            enabled: !page.active
            displayHint: Kirigami.DisplayHint.AlwaysHide
            onTriggered: deleteDialog.open()
        }
    ]

    header: Controls.TabBar {
        id: tabs
        Controls.TabButton {
            text: qsTr("Screen")
            icon.name: "video-display"
            width: implicitWidth
        }
        Controls.TabButton {
            text: qsTr("Overview")
            icon.name: "dialog-information"
            width: implicitWidth
        }
        Controls.TabButton {
            text: qsTr("Settings")
            icon.name: "configure"
            width: implicitWidth
        }
        Controls.TabButton {
            text: qsTr("Snapshots")
            icon.name: "camera-photo"
            width: implicitWidth
        }
        Controls.TabButton {
            text: qsTr("Log")
            icon.name: "text-x-log"
            width: implicitWidth
        }
    }

    StackLayout {
        anchors.fill: parent
        currentIndex: tabs.currentIndex

        ScreenView {
            machineId: page.machineId
            summary: page.summary
            details: page.details
            shown: tabs.currentIndex === 0
            onStartRequested: page.start()
            onOpenHost: page.openHost()
            onDetach: page.detach(page.machineId)
        }
        OverviewView {
            machineId: page.machineId
            summary: page.summary
            details: page.details
            onOpenHost: page.openHost()
        }
        SettingsView {
            details: page.details
            active: page.active
            onSaved: page.reload()
        }
        SnapshotsView {
            machineId: page.machineId
            active: page.active
            shown: tabs.currentIndex === 3
        }
        LogView {
            machineId: page.machineId
            active: page.active
            shown: tabs.currentIndex === 4
        }
    }

    Kirigami.PromptDialog {
        id: deleteDialog
        title: qsTr("Delete %1?").arg(page.summary.name)
        subtitle: qsTr("Its disks, UEFI variables and TPM are deleted with it. This cannot be undone.")
        standardButtons: Kirigami.Dialog.Cancel
        customFooterActions: Kirigami.Action {
            text: qsTr("Delete")
            icon.name: "edit-delete"
            onTriggered: {
                deleteDialog.close()
                page.act("vm.delete", {}, function (r, e) {
                    if (!e) page.deleted()
                })
            }
        }
    }

    Kirigami.PromptDialog {
        id: cloneDialog
        title: qsTr("Duplicate %1").arg(page.summary.name)
        standardButtons: Kirigami.Dialog.Cancel
        ColumnLayout {
            Controls.TextField {
                id: cloneName
                Layout.fillWidth: true
                placeholderText: qsTr("%1 copy").arg(page.summary.name)
            }
            Controls.CheckBox {
                id: linked
                text: qsTr("Linked copy (fast and small; the original's disks must then stay as they are)")
            }
        }
        customFooterActions: Kirigami.Action {
            text: qsTr("Duplicate")
            icon.name: "edit-copy"
            enabled: page.pending === ""
            onTriggered: {
                page.act("vm.clone", { name: cloneName.text || null, linked: linked.checked }, function (r, e) {
                    cloneDialog.close()
                    if (!e) applicationWindow().openMachine(r.config.id)
                })
            }
        }
    }
}
