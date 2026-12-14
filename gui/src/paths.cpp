#include "paths.h"

#include <QCoreApplication>
#include <QDir>
#include <QFileInfo>
#include <QStandardPaths>
#include <unistd.h>

namespace Paths
{

QString runtimeDir()
{
    const QString own = qEnvironmentVariable("VCUBE_RUNTIME_DIR");
    if (!own.isEmpty()) {
        return own;
    }
    const QString xdg = qEnvironmentVariable("XDG_RUNTIME_DIR");
    if (!xdg.isEmpty()) {
        return xdg + QStringLiteral("/virtualcube");
    }
    return QStringLiteral("/tmp/vcube-%1").arg(getuid());
}

QString socketPath()
{
    const QString own = qEnvironmentVariable("VCUBE_SOCKET");
    if (!own.isEmpty()) {
        return own;
    }
    return runtimeDir() + QStringLiteral("/engine.sock");
}

QString engineBinary()
{
    const QString own = qEnvironmentVariable("VCUBED");
    if (!own.isEmpty() && QFileInfo(own).isExecutable()) {
        return own;
    }
    const QDir here(QCoreApplication::applicationDirPath());
    for (const QString &candidate : {here.filePath(QStringLiteral("vcubed")), here.filePath(QStringLiteral("../libexec/virtualcube/vcubed")),
                                     QStringLiteral("/usr/libexec/virtualcube/vcubed"), QStringLiteral("/usr/local/libexec/virtualcube/vcubed")}) {
        if (QFileInfo(candidate).isExecutable()) {
            return QFileInfo(candidate).canonicalFilePath();
        }
    }
    return QStandardPaths::findExecutable(QStringLiteral("vcubed"));
}

}
