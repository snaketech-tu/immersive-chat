'use strict';

/**
 * Windows focus helpers: remember which window (the game) was in front when the reply
 * hotkey was pressed, and hand the focus back to it after sending.
 * Uses koffi (prebuilt FFI, no compiler needed). On other platforms or if koffi is
 * missing everything degrades to no-ops and Electron's normal focus handling is used.
 */

let api = null;

function load() {
  if (api !== null) return api;
  api = false;
  if (process.platform !== 'win32') return api;
  try {
    const koffi = require('koffi');
    const user32 = koffi.load('user32.dll');
    api = {
      GetForegroundWindow: user32.func('uintptr_t __stdcall GetForegroundWindow()'),
      SetForegroundWindow: user32.func('bool __stdcall SetForegroundWindow(uintptr_t hWnd)'),
      IsWindow: user32.func('bool __stdcall IsWindow(uintptr_t hWnd)'),
      IsIconic: user32.func('bool __stdcall IsIconic(uintptr_t hWnd)'),
      keybd_event: user32.func('void __stdcall keybd_event(uint8_t bVk, uint8_t bScan, uint32_t dwFlags, uintptr_t dwExtraInfo)'),
    };
  } catch (err) {
    console.warn('Fokus-Helfer nicht verfügbar:', err.message);
  }
  return api;
}

const toNumber = (v) => (typeof v === 'bigint' ? Number(v) : v);

/** HWND of a BrowserWindow as a number. */
function hwndOf(win) {
  const buf = win.getNativeWindowHandle();
  return buf.length >= 8 ? Number(buf.readBigUInt64LE(0)) : buf.readUInt32LE(0);
}

function getForeground() {
  const a = load();
  return a ? toNumber(a.GetForegroundWindow()) : 0;
}

/**
 * Bring `win` to the front. Pressing the global hotkey normally grants us the right to do
 * that; if Windows still refuses, the usual "tap Alt" trick unlocks SetForegroundWindow.
 */
function bringToFront(win) {
  win.show();
  win.focus();
  const a = load();
  if (!a) return;
  const own = hwndOf(win);
  if (toNumber(a.GetForegroundWindow()) === own) return;
  const VK_MENU = 0x12, KEYUP = 0x2;
  a.keybd_event(VK_MENU, 0, 0, 0);
  a.SetForegroundWindow(own);
  a.keybd_event(VK_MENU, 0, KEYUP, 0);
  win.focus();
}

/** Give the focus back to a previously remembered window (the game). */
function restore(hwnd) {
  const a = load();
  if (!a || !hwnd) return false;
  if (!a.IsWindow(hwnd) || a.IsIconic(hwnd)) return false;
  return Boolean(a.SetForegroundWindow(hwnd));
}

module.exports = { getForeground, bringToFront, restore, hwndOf, available: () => Boolean(load()) };
