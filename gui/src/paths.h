// Where the engine's socket and program are, as vcube-api's paths.rs finds them.
#pragma once

#include <QString>

namespace Paths
{
QString runtimeDir();
QString socketPath();
// vcubed: beside this program, in ../libexec/virtualcube, or on PATH; empty if missing.
QString engineBinary();
}
