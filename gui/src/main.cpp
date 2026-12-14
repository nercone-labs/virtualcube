// VirtualCUBE's window: a client of the engine (vcubed), in Qt Quick and Kirigami.

#include "engineclient.h"
#include "machinemodel.h"

#include <QApplication>
#include <QCommandLineParser>
#include <QDir>
#include <QIcon>
#include <QLibraryInfo>
#include <QLocalServer>
#include <QLocalSocket>
#include <QLocale>
#include <QQmlApplicationEngine>
#include <QQmlContext>
#include <QQmlExpression>
#include <QQuickStyle>
#include <QQuickWindow>
#include <QTranslator>
#include <unistd.h>

#ifndef VIRTUALCUBE_VERSION
#define VIRTUALCUBE_VERSION "0.0.0"
#endif

// One window per user: a second start hands its --machine to the first and exits.
static QString instanceName()
{
    return QStringLiteral("virtualcube-window-%1").arg(getuid());
}

static bool handOver(const QString &machine)
{
    QLocalSocket s;
    s.connectToServer(instanceName());
    if (!s.waitForConnected(500)) {
        return false;
    }
    s.write(machine.toUtf8() + '\n');
    s.waitForBytesWritten(500);
    s.disconnectFromServer();
    return true;
}

int main(int argc, char *argv[])
{
    QApplication app(argc, argv);
    QApplication::setApplicationName(QStringLiteral("virtualcube"));
    QApplication::setOrganizationName(QStringLiteral("nercone"));
    QApplication::setOrganizationDomain(QStringLiteral("nercone.dev"));
    QApplication::setApplicationDisplayName(QStringLiteral("VirtualCUBE"));
    QApplication::setApplicationVersion(QStringLiteral(VIRTUALCUBE_VERSION));
    QApplication::setDesktopFileName(QStringLiteral("dev.nercone.VirtualCUBE"));
    // Desktops whose icon theme lacks names Kirigami apps use fall back to Breeze, when it
    // is installed.
    QIcon::setFallbackThemeName(QStringLiteral("breeze"));
    if (QIcon::themeName().isEmpty() || QIcon::themeName() == QLatin1String("hicolor")) {
        QIcon::setThemeName(QStringLiteral("breeze"));
    }
    QApplication::setWindowIcon(QIcon::fromTheme(QStringLiteral("dev.nercone.VirtualCUBE"), QIcon(QStringLiteral(":/icons/virtualcube.svg"))));

    QTranslator qtTranslator;
    if (qtTranslator.load(QLocale(), QStringLiteral("qtbase"), QStringLiteral("_"), QLibraryInfo::path(QLibraryInfo::TranslationsPath))) {
        QApplication::installTranslator(&qtTranslator);
    }
    QTranslator translator;
    if (translator.load(QLocale(), QStringLiteral("virtualcube"), QStringLiteral("_"), QStringLiteral(":/i18n"))) {
        QApplication::installTranslator(&translator);
    }

    QCommandLineParser parser;
    parser.setApplicationDescription(QCoreApplication::translate("main", "Run and manage virtual machines."));
    parser.addHelpOption();
    parser.addVersionOption();
    QCommandLineOption machine(QStringList{QStringLiteral("m"), QStringLiteral("machine")},
                               QCoreApplication::translate("main", "Open the machine NAME (its name or ID)."), QStringLiteral("NAME"));
    parser.addOption(machine);
    QCommandLineOption separate(QStringLiteral("new-window"), QCoreApplication::translate("main", "Open a window even if one is open."));
    parser.addOption(separate);
    parser.process(app);
    const QString initialMachine = parser.value(machine);

    if (!parser.isSet(separate) && handOver(initialMachine)) {
        return 0;
    }
    QLocalServer instance;
    QLocalServer::removeServer(instanceName());
    instance.listen(instanceName());

    // Kirigami looks its best with the desktop's own style; elsewhere with its own.
    // The desktop style follows the system's widget style, colours and fonts, on any
    // desktop; Breeze's own Qt Quick style comes next, then Fusion.
    if (QQuickStyle::name().isEmpty()) {
        const QDir qml(QLibraryInfo::path(QLibraryInfo::QmlImportsPath));
        if (qml.exists(QStringLiteral("org/kde/desktop"))) {
            QQuickStyle::setStyle(QStringLiteral("org.kde.desktop"));
        } else if (qml.exists(QStringLiteral("org/kde/breeze"))) {
            QQuickStyle::setStyle(QStringLiteral("org.kde.breeze"));
        } else {
            QQuickStyle::setStyle(QStringLiteral("Fusion"));
        }
        QQuickStyle::setFallbackStyle(QStringLiteral("Fusion"));
    }

    EngineClient::instance()->start();
    MachineModel::instance();

    QQmlApplicationEngine engine;
    engine.setInitialProperties({{QStringLiteral("initialMachine"), initialMachine}});
    QObject::connect(&engine, &QQmlApplicationEngine::objectCreationFailed, &app, [] { QCoreApplication::exit(1); }, Qt::QueuedConnection);
    engine.loadFromModule("VirtualCube", "Main");
    if (engine.rootObjects().isEmpty()) {
        return 1;
    }
    QObject *root = engine.rootObjects().constFirst();
    QObject::connect(&instance, &QLocalServer::newConnection, root, [&instance, root] {
        QLocalSocket *s = instance.nextPendingConnection();
        QObject::connect(s, &QLocalSocket::readyRead, root, [s, root] {
            if (!s->canReadLine()) {
                return;
            }
            const QString line = QString::fromUtf8(s->readLine()).trimmed();
            // With VIRTUALCUBE_TEST set, the tests drive the window: `shot:PATH` saves a
            // picture of it, `eval:CODE` runs QML JavaScript in it.
            static const bool testing = qEnvironmentVariableIsSet("VIRTUALCUBE_TEST");
            if (testing && line.startsWith(QLatin1String("shot:"))) {
                auto *w = qobject_cast<QQuickWindow *>(root);
                const bool ok = w && w->grabWindow().save(line.mid(5));
                s->write(ok ? "ok\n" : "failed\n");
                s->flush();
            } else if (testing && line.startsWith(QLatin1String("eval:"))) {
                QQmlExpression expr(qmlContext(root), root, line.mid(5));
                const QVariant v = expr.evaluate();
                s->write((expr.hasError() ? expr.error().toString() : v.toString()).toUtf8() + '\n');
                s->flush();
            } else {
                QMetaObject::invokeMethod(root, "activate", Q_ARG(QVariant, line));
            }
            s->disconnectFromServer();
        });
        QObject::connect(s, &QLocalSocket::disconnected, s, &QObject::deleteLater);
    });
    return app.exec();
}
