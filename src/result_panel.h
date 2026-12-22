#pragma once
#include <stddef.h>
#include <stdint.h>

// Main thread only; screen points as in popup_panel.h. Keep in sync with assist.rs.
typedef struct {
    const char *title;
    int32_t command;  // returned by pb_result_take_click
    uint32_t enabled;
    uint32_t primary;
} PBResultButton;

typedef struct {
    const char *title;
    const char *destination;
    const char *text;
    const char *note;
    uint32_t background;
    uint32_t border;
    uint32_t foreground;
    uint32_t accent;
    uint32_t accent_text;
    uint32_t material_mode;  // as in PBStyle
    double opacity;
    uint32_t dim;            // the text is a message, not a result
    uint32_t phase;          // PBResultPhase
    // Other commands for the same text; `primary` marks the one on show.
    const PBResultButton *tabs;
    size_t tab_count;
} PBResultContent;

typedef enum {
    PBResultAsking = 0,   // a question before anything is sent
    PBResultWaiting = 1,  // sent, nothing back yet
    PBResultWriting = 2,
    PBResultDone = 3,
    PBResultProblem = 4,
} PBResultPhase;

#define PB_RESULT_WIDTH 380.0
#define PB_RESULT_MAX_HEIGHT 360.0
#define PB_RESULT_CLOSE 0

void *pb_result_create(void (*wake)(void *), void *context);
void pb_result_destroy(void *handle);
// `edge` is the panel's top, or its bottom when `upward`: the side next to the selection
// stays put while the text grows. A panel the person has moved grows from where it is.
void pb_result_show(void *handle, double x, double edge, uint32_t upward);
void pb_result_update(void *handle, const PBResultContent *content,
                      const PBResultButton *buttons, size_t count);
// Draw a tick over a button that has done its work.
void pb_result_confirm(void *handle, int32_t command);
void pb_result_dismiss(void *handle);
int32_t pb_result_take_click(void *handle);
