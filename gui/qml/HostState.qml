pragma Singleton

import QtQuick
import VirtualCube

// What the host can do, shared by every page, and installing what it lacks.
QtObject {
    id: host

    property var report: ({})
    property var devices: ({ pci: [], usb: [], cameras: [], render_nodes: [], bridges: [], taps: [] })
    property bool loading: false
    property bool fixing: false
    property string fixText: ""
    // The outcome of the last fix: {ok, message, relogin}.
    property var lastFix: null

    readonly property var capabilities: report.capabilities || []
    readonly property int missingCount: capabilities.filter(c => !c.available && c.fix).length

    function capability(id) {
        for (var i = 0; i < capabilities.length; i++) {
            if (capabilities[i].id === id) return capabilities[i]
        }
        return null
    }

    // Whether the host has `id`; true while it is not known yet, so nothing warns early.
    function has(id) {
        var c = capability(id)
        return c === null || c.available
    }

    function refresh(probe) {
        loading = true
        EngineClient.call("host.info", { refresh: !!probe }, function (r, e) {
            loading = false
            if (!e) report = r
        })
    }

    function loadDevices() {
        EngineClient.call("host.devices", {}, function (r, e) {
            if (!e) devices = r
        })
    }

    // Installs the fixes `ids` (asking for the password through the desktop).
    function fix(ids) {
        if (fixing || ids.length === 0) return
        fixing = true
        fixText = qsTr("Installing…")
        lastFix = null
        EngineClient.call("host.fix", { ids: ids }, function (r, e) {
            fixing = false
            fixText = ""
            if (e) {
                lastFix = { ok: false, message: e.message, relogin: false }
            } else {
                lastFix = { ok: true, message: r.relogin ? qsTr("Installed. Log out and back in for the new group to apply.") : qsTr("Installed. Machines get it at their next start."), relogin: r.relogin }
            }
            refresh(true)
        })
    }

    function fixAll() {
        var ids = []
        capabilities.forEach(function (c) {
            if (!c.available && c.fix && c.fix.automatic && ids.indexOf(c.fix.id) < 0) ids.push(c.fix.id)
        })
        fix(ids)
    }

    property Connections engineConnection: Connections {
        target: EngineClient
        function onReady() {
            host.refresh(false)
            host.loadDevices()
        }
    }

    property Connections modelConnection: Connections {
        target: MachineModel
        function onHostChanged() {
            host.refresh(false)
        }
        function onProgress(task, text, done) {
            if (task === "host.fix" && !done) host.fixText = text
        }
    }
}
