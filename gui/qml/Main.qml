import QtQuick
import QtQuick.Controls as Controls
import QtQuick.Layouts
import QtCore
import org.kde.kirigami as Kirigami
import VirtualCube

Kirigami.ApplicationWindow {
    id: root

    // The machine --machine named, opened once the library has loaded.
    property string initialMachine: ""
    property string currentId: ""
    property int revision: 0
    readonly property var current: revision, currentId ? MachineModel.get(currentId) : null
    readonly property bool wide: width > Kirigami.Units.gridUnit * 44

    title: current && current.name ? current.name + " — VirtualCUBE" : "VirtualCUBE"
    width: Kirigami.Units.gridUnit * 72
    height: Kirigami.Units.gridUnit * 46
    minimumWidth: Kirigami.Units.gridUnit * 26
    minimumHeight: Kirigami.Units.gridUnit * 22

    Settings {
        category: "window"
        property alias width: root.width
        property alias height: root.height
    }

    pageStack.defaultColumnWidth: Kirigami.Units.gridUnit * 19
    pageStack.globalToolBar.style: Kirigami.ApplicationHeaderStyle.ToolBar
    pageStack.globalToolBar.showNavigationButtons: Kirigami.ApplicationHeaderStyle.ShowBackButton
    pageStack.columnView.columnResizeMode: wide ? Kirigami.ColumnView.FixedColumns : Kirigami.ColumnView.SingleColumn
    pageStack.initialPage: LibraryPage {
        currentId: root.currentId
        onOpen: id => root.openMachine(id)
        onNewMachine: root.newMachine()
        onHostSetup: root.openHost()
    }

    globalDrawer: Kirigami.GlobalDrawer {
        isMenu: true
        actions: [
            Kirigami.Action {
                text: qsTr("New Machine…")
                icon.name: "list-add"
                shortcut: StandardKey.New
                onTriggered: root.newMachine()
            },
            Kirigami.Action {
                text: qsTr("Host Setup")
                icon.name: "preferences-system"
                onTriggered: root.openHost()
            },
            Kirigami.Action {
                text: qsTr("About VirtualCUBE")
                icon.name: "help-about"
                onTriggered: aboutDialog.open()
            },
            Kirigami.Action {
                text: qsTr("Quit")
                icon.name: "application-exit"
                shortcut: StandardKey.Quit
                onTriggered: Qt.quit()
            }
        ]
    }

    // Opens a machine's page beside the library.
    function openMachine(id) {
        currentId = id
        while (pageStack.depth > 1) pageStack.pop()
        pageStack.push(machinePage, { machineId: id })
        pageStack.currentIndex = pageStack.depth - 1
    }

    function openHost() {
        currentId = ""
        while (pageStack.depth > 1) pageStack.pop()
        pageStack.push(hostPage)
        pageStack.currentIndex = pageStack.depth - 1
    }

    function newMachine() {
        currentId = ""
        while (pageStack.depth > 1) pageStack.pop()
        pageStack.push(newMachinePage)
        pageStack.currentIndex = pageStack.depth - 1
    }

    // Called when `virtualcube --machine NAME` is started while this window is open.
    function activate(name) {
        root.raise()
        root.requestActivate()
        if (name) openNamed(name)
    }

    function openNamed(name) {
        var id = MachineModel.find(name)
        if (id) openMachine(id)
        else showPassiveNotification(qsTr("No machine is called %1.").arg(name))
    }

    // Opens a machine's screen in a window of its own.
    function openScreenWindow(id) {
        var w = screenWindow.createObject(null, { machineId: id })
        w.show()
    }

    Component {
        id: machinePage
        MachinePage {
            onDeleted: {
                root.currentId = ""
                while (root.pageStack.depth > 1) root.pageStack.pop()
            }
            onOpenHost: root.openHost()
            onDetach: id => root.openScreenWindow(id)
        }
    }
    Component {
        id: hostPage
        HostPage {}
    }
    Component {
        id: newMachinePage
        NewMachinePage {
            onCreated: id => root.openMachine(id)
            onCancelled: {
                while (root.pageStack.depth > 1) root.pageStack.pop()
            }
        }
    }
    Component {
        id: screenWindow
        ScreenWindow {}
    }

    Connections {
        target: MachineModel
        function onNotice(id, level, text) {
            if (level !== "info") root.showPassiveNotification(text, level === "error" ? "long" : "short")
        }
        function onLoadedChanged() {
            if (MachineModel.loaded && root.initialMachine) {
                root.openNamed(root.initialMachine)
                root.initialMachine = ""
            }
        }
        function onMachineChanged(id) {
            root.revision++
            if (id === root.currentId && MachineModel.indexOf(id) < 0) {
                root.currentId = ""
                while (root.pageStack.depth > 1) root.pageStack.pop()
            }
        }
    }

    // While the engine is not reachable, nothing else can be done.
    Rectangle {
        anchors.fill: parent
        z: 1000
        visible: !EngineClient.connected
        color: Kirigami.Theme.backgroundColor

        MouseArea {
            anchors.fill: parent
            hoverEnabled: true
        }
        Kirigami.PlaceholderMessage {
            anchors.centerIn: parent
            width: parent.width - Kirigami.Units.gridUnit * 4
            icon.source: "qrc:/qt/qml/VirtualCube/icons/virtualcube.svg"
            text: qsTr("Connecting to the VirtualCUBE engine")
            explanation: EngineClient.status
            Controls.BusyIndicator {
                Layout.alignment: Qt.AlignHCenter
                running: parent.visible
            }
        }
    }

    Kirigami.Dialog {
        id: aboutDialog
        title: qsTr("About VirtualCUBE")
        standardButtons: Kirigami.Dialog.Close
        padding: Kirigami.Units.largeSpacing * 2
        ColumnLayout {
            spacing: Kirigami.Units.largeSpacing
            Kirigami.Icon {
                Layout.alignment: Qt.AlignHCenter
                source: "qrc:/qt/qml/VirtualCube/icons/virtualcube.svg"
                implicitWidth: Kirigami.Units.iconSizes.huge
                implicitHeight: implicitWidth
            }
            Kirigami.Heading {
                Layout.alignment: Qt.AlignHCenter
                text: "VirtualCUBE " + Qt.application.version
            }
            Controls.Label {
                Layout.alignment: Qt.AlignHCenter
                Layout.maximumWidth: Kirigami.Units.gridUnit * 24
                wrapMode: Text.Wrap
                horizontalAlignment: Text.AlignHCenter
                text: qsTr("Virtual machines for Linux, on QEMU and KVM.")
            }
            Controls.Label {
                Layout.alignment: Qt.AlignHCenter
                color: Kirigami.Theme.disabledTextColor
                text: EngineClient.connected ? qsTr("Engine %1, process %2").arg(EngineClient.info.version).arg(EngineClient.info.pid) : ""
            }
            Kirigami.UrlButton {
                Layout.alignment: Qt.AlignHCenter
                url: "https://github.com/nercone-labs/virtualcube"
            }
        }
    }
}
