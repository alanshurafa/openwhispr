// Holding Shift on the hotkey press that ends a dictation pastes it without
// the automatic Enter. The key listener reports Shift with that press; the
// paste reads and clears it.
let skipNext = false;
let markedAt = 0;

function markHotkeyPress(shiftHeld) {
  skipNext = shiftHeld === true;
  markedAt = Date.now();
}

function consumeSkipSubmit() {
  const skip = skipNext && Date.now() - markedAt < 10 * 60 * 1000;
  skipNext = false;
  return skip;
}

module.exports = { markHotkeyPress, consumeSkipSubmit };
