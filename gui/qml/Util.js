.pragma library

// Formatting shared by the pages.

function bytes(n) {
    n = Number(n) || 0
    if (n >= 1099511627776) return (n / 1099511627776).toFixed(1) + " TiB"
    if (n >= 1073741824) return (n / 1073741824).toFixed(1) + " GiB"
    if (n >= 1048576) return Math.round(n / 1048576) + " MiB"
    if (n >= 1024) return Math.round(n / 1024) + " KiB"
    return Math.round(n) + " B"
}

function mib(n) {
    return bytes((Number(n) || 0) * 1048576)
}

function rate(n) {
    return bytes(n) + "/s"
}

function percent(share) {
    return Math.round((Number(share) || 0) * 100) + "%"
}

function active(state) {
    return state === "running" || state === "paused" || state === "stopping"
}

function stateLabel(state) {
    switch (state) {
    case "running": return qsTr("Running")
    case "paused": return qsTr("Paused")
    case "starting": return qsTr("Starting…")
    case "stopping": return qsTr("Shutting down…")
    default: return qsTr("Off")
    }
}

function osLabel(os) {
    switch (os) {
    case "windows": return qsTr("Windows")
    case "linux": return qsTr("Linux")
    default: return qsTr("Other")
    }
}

function osIcon(os) {
    switch (os) {
    case "windows": return "computer"
    case "linux": return "computer-laptop"
    default: return "computer"
    }
}

function duration(seconds) {
    seconds = Math.max(0, Math.floor(seconds))
    var d = Math.floor(seconds / 86400)
    var h = Math.floor(seconds % 86400 / 3600)
    var m = Math.floor(seconds % 3600 / 60)
    var s = seconds % 60
    function two(x) { return x < 10 ? "0" + x : "" + x }
    if (d > 0) return qsTr("%1 d %2:%3").arg(d).arg(two(h)).arg(two(m))
    return h + ":" + two(m) + ":" + two(s)
}

function deepCopy(o) {
    return JSON.parse(JSON.stringify(o))
}

// Reads `a.b.c` of an object.
function at(o, path) {
    var parts = path.split(".")
    for (var i = 0; i < parts.length; i++) {
        if (o === null || o === undefined) return undefined
        o = o[parts[i]]
    }
    return o
}

// A copy of `o` with `a.b.c` set to `value`.
function withValue(o, path, value) {
    var c = deepCopy(o)
    var parts = path.split(".")
    var t = c
    for (var i = 0; i < parts.length - 1; i++) {
        if (t[parts[i]] === null || t[parts[i]] === undefined) t[parts[i]] = {}
        t = t[parts[i]]
    }
    t[parts[parts.length - 1]] = value
    return c
}

function fileName(path) {
    var s = String(path || "")
    var i = s.lastIndexOf("/")
    return i < 0 ? s : s.substring(i + 1)
}
