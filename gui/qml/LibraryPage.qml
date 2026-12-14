import QtQuick
import QtQuick.Controls as Controls
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import VirtualCube

// Every machine, with its state and, while it runs, a live picture.
Kirigami.ScrollablePage {
    id: page

    property string currentId
    signal open(string id)
    signal newMachine()
    signal hostSetup()

    title: qsTr("Machines")

    actions: [
        Kirigami.Action {
            text: qsTr("New")
            icon.name: "list-add"
            tooltip: qsTr("Create a machine (Ctrl+N)")
            onTriggered: page.newMachine()
        },
        Kirigami.Action {
            text: qsTr("Host Setup")
            icon.name: "preferences-system"
            displayHint: Kirigami.DisplayHint.IconOnly
            tooltip: HostState.missingCount > 0 ? qsTr("%n thing(s) this host could add", "", HostState.missingCount) : qsTr("What this host can do")
            onTriggered: page.hostSetup()
        }
    ]

    // What the host could add, one click away.
    footer: Controls.ToolBar {
        visible: HostState.missingCount > 0
        position: Controls.ToolBar.Footer
        contentItem: Controls.ToolButton {
            icon.name: "emblem-important"
            text: qsTr("%n part(s) to install for some features", "", HostState.missingCount)
            onClicked: page.hostSetup()
        }
    }

    ListView {
        id: list
        model: MachineModel
        currentIndex: MachineModel.indexOf(page.currentId)
        spacing: 0
        reuseItems: true

        delegate: MachineDelegate {
            width: ListView.view.width
            highlighted: machineId === page.currentId
            onClicked: page.open(machineId)
        }

        Kirigami.PlaceholderMessage {
            anchors.centerIn: parent
            width: parent.width - Kirigami.Units.gridUnit * 4
            visible: MachineModel.loaded && list.count === 0
            icon.name: "computer"
            text: qsTr("No machines yet")
            explanation: qsTr("Create one, then start it with an installer ISO.")
            helpfulAction: Kirigami.Action {
                text: qsTr("New Machine…")
                icon.name: "list-add"
                onTriggered: page.newMachine()
            }
        }
    }
}
