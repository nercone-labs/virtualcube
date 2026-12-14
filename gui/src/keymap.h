// Keys of the host keyboard as Linux key codes, which the engine sends to the guest.
#pragma once

#include <QtGlobal>

class QKeyEvent;

namespace Keymap
{
// The Linux key code of the key `e` is about: from the X or Wayland key code (the key's
// place, whatever the layout), else from what it types.
quint32 evdevFor(const QKeyEvent *e);
}
