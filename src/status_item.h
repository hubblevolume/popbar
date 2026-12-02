#pragma once
#include <stdint.h>

// Main thread only. ns_view is the AppKit view for the owned root window.
enum { PBStatusOpen = 1, PBStatusSettings, PBStatusToggleMode, PBStatusQuit };
void *pb_status_create(void *ns_view, void (*wake)(void *), void *context);
void pb_status_destroy(void *handle);
uint32_t pb_status_set_mode(void *handle, uint32_t only);
// Whether the system actually laid the item out in a menu bar. macOS parks
// items it cannot fit at (0, -33) with no screen; menu-bar-only mode must not
// hide the Dock icon when that happens.
uint32_t pb_status_placed(void *handle);
int32_t pb_status_take_command(void *handle);
void pb_status_prepare_hidden_start(void *handle);
void pb_status_open_window(void *handle);
void pb_restore_regular_activation(void);
