cmake_minimum_required(VERSION 3.21)

# VirtualCUBE's window: Qt Quick and Kirigami, a client of the engine (vcubed).
# Needs Qt 6.5 or later (Core, Gui, Widgets, Qml, Quick, QuickControls2, LinguistTools) to
# build, and Kirigami and Kirigami Addons (KF6) at run time.

file(READ "${CMAKE_CURRENT_SOURCE_DIR}/../Cargo.toml" CARGO_TOML)
string(REGEX MATCH "\nversion = \"([0-9]+\\.[0-9]+\\.[0-9]+)\"" _ "${CARGO_TOML}")
set(VIRTUALCUBE_VERSION "${CMAKE_MATCH_1}")

project(virtualcube VERSION ${VIRTUALCUBE_VERSION} LANGUAGES CXX)

set(CMAKE_CXX_STANDARD 20)
set(CMAKE_CXX_STANDARD_REQUIRED ON)

find_package(Qt6 6.5 REQUIRED COMPONENTS Core Gui Widgets Qml Quick QuickControls2 LinguistTools)
qt_standard_project_setup(REQUIRES 6.5)
qt_policy(SET QTP0004 NEW)

# Kirigami is only needed at run time; finding it here warns early when it is missing.
find_package(KF6Kirigami 6.0 QUIET)
if(NOT KF6Kirigami_FOUND)
    message(WARNING "Kirigami (KF6) was not found: the window needs it, and Kirigami Addons, at run time")
endif()

qt_add_executable(virtualcube
    src/main.cpp
)

set_source_files_properties(qml/HostState.qml PROPERTIES QT_QML_SINGLETON_TYPE TRUE)

qt_add_qml_module(virtualcube
    URI VirtualCube
    VERSION 1.0
    QML_FILES
        qml/Main.qml
        qml/HostState.qml
        qml/LibraryPage.qml
        qml/MachineDelegate.qml
        qml/MachinePage.qml
        qml/ScreenView.qml
        qml/OverviewView.qml
        qml/SettingsView.qml
        qml/SnapshotsView.qml
        qml/LogView.qml
        qml/HostPage.qml
        qml/NewMachinePage.qml
        qml/ScreenWindow.qml
        qml/Sparkline.qml
        qml/StateBadge.qml
        qml/FixMessage.qml
        qml/Util.js
        qml/EngineStrings.js
    SOURCES
        src/engineconnection.h src/engineconnection.cpp
        src/engineclient.h src/engineclient.cpp
        src/machinemodel.h src/machinemodel.cpp
        src/displayitem.h src/displayitem.cpp
        src/keymap.h src/keymap.cpp
        src/paths.h src/paths.cpp
    RESOURCES
        icons/virtualcube.svg
)

qt_add_translations(virtualcube
    TS_FILES i18n/virtualcube_ja.ts
    PLURALS_TS_FILE i18n/virtualcube_en.ts
    RESOURCE_PREFIX /i18n
    LUPDATE_OPTIONS -no-obsolete
)

target_include_directories(virtualcube PRIVATE ${CMAKE_CURRENT_SOURCE_DIR}/src)
target_compile_definitions(virtualcube PRIVATE VIRTUALCUBE_VERSION="${VIRTUALCUBE_VERSION}" QT_NO_KEYWORDS)
target_link_libraries(virtualcube PRIVATE Qt6::Core Qt6::Gui Qt6::Widgets Qt6::Qml Qt6::Quick Qt6::QuickControls2)

include(GNUInstallDirs)
install(TARGETS virtualcube RUNTIME DESTINATION ${CMAKE_INSTALL_BINDIR})
