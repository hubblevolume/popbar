#pragma once
#include <stdint.h>
#include <stddef.h>

// Main thread only. Window positions use global CoreGraphics screen points;
// colors are straight RGBA with red in the high byte. Keep in sync with mac.rs.
typedef struct {
    const char *title;
    const char *symbol;
    double width;
    uint32_t enabled;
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
    uint32_t passive;
    uint32_t material_mode; // 0 = light vibrancy, 1 = dark vibrancy, 2 = custom solid/translucent
    uint32_t popup_under;   // 0 = above selection, 1 = below selection
    double opacity;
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
