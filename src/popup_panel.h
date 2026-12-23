#pragma once
#include <stdint.h>
#include <stddef.h>

// Main thread only. Window positions use global CoreGraphics screen points;
// colors are straight RGBA with red in the high byte. Keep in sync with mac.rs.
typedef struct {
    const char *title;
    const char *symbol;
    double width;
    uint32_t enabled;   // 0 = not available, 1 = a button, 2 = plain words that are not a button
    const char *detail; // shown outside a second row while the pointer is on the item; may be NULL
} PBItem;

typedef struct {
    double height;
    double radius;
    double font_size;
    double icon_side;
    double label_gap;
    double padding;
    uint32_t background;
    uint32_t border;
    uint32_t foreground;
    uint32_t highlight;
    uint32_t highlight_text;
    uint32_t show_labels;
    uint32_t passive;       // 1 = a message, 2 = only a tick the bar folds into
    uint32_t material_mode; // 0 = light vibrancy, 1 = dark vibrancy, 2 = custom solid/translucent
    uint32_t popup_under;   // 0 = above selection, 1 = below selection; the bar grows away from it
    double opacity;
    uint32_t magnify;       // icons swell under the pointer
    uint32_t second_row;    // grows out of another bar
    uint32_t glow[6];       // light that runs once round the edge on arrival, tail to head
    uint32_t glow_count;    // 0 = none
} PBStyle;

void *pb_panel_create(void);
void pb_panel_set_wake(void *handle, void (*wake)(void *), void *context);
void pb_panel_destroy(void *handle);
void pb_panel_hide(void *handle);
void pb_panel_dismiss(void *handle);
// Render the same compact SF Symbol for the settings and demo previews.
uint32_t pb_symbol_rgba(const char *symbol, uint8_t *rgba, size_t pixels);
void pb_panel_show(void *handle, double x, double y, const PBStyle *style,
                   const PBItem *items, size_t count);
int32_t pb_panel_take_click(void *handle);
// The item the pointer has just settled on, or -1. Reported once per visit.
int32_t pb_panel_take_settled(void *handle);
// Keep this item lit while its second row is open; -1 lets go.
void pb_panel_hold(void *handle, int32_t index);
// Where the panel is, as x, y, width, height. Returns 0 while it is hidden.
uint32_t pb_panel_frame(void *handle, double *frame);
// How much an icon swells when the pointer is this many slots from its centre, from 0 to 1.
double pb_lens_weight(double slots);
