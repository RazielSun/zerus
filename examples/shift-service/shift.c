// Shift Desk. The guest owns its dependency graph and retry policy.
#include <stdint.h>

enum Event { INIT, OBSERVE, WAKE, RECEIPT, ACTION };
enum Status { UNSEEN, IDLE, BUSY, OFFLINE };
enum Action { PAUSE = 1, RESUME, RETRY };
enum Outcome { QUEUED, DONE, PENDING, ACCEPTED, REFUSED, UNKNOWN };
enum TaskId { PREPARE, SEND, TASK_COUNT };

typedef struct {
    const char *label;
    int prerequisite;
} Task;

static const Task tasks[TASK_COUNT] = {
    [PREPARE] = {"Prepare brief", -1},
    [SEND] = {"Send brief", PREPARE},
};

// Only byte fields go on disk. Keep the first attempt through an explicit retry.
typedef struct {
    uint8_t outcome;
    uint8_t observed_cursor[4];
} Attempt;

typedef struct {
    uint8_t current;
    Attempt attempts[2];
} StageRun;

typedef struct {
    uint8_t version, observed, paused;
    StageRun stages[TASK_COUNT];
} Desk;
_Static_assert(sizeof(Desk) == 25, "Shift Desk v1 state format");

static int ready(const Desk *desk, int id) {
    int prior = tasks[id].prerequisite;
    return prior < 0 || desk->stages[prior].attempts[0].outcome == DONE;
}

static int waiting(const Desk *desk) {
    const StageRun *send = &desk->stages[SEND];
    return send->attempts[send->current].outcome == QUEUED;
}

static int eligible(const Desk *desk) {
    return waiting(desk) && !desk->paused && desk->observed == IDLE;
}

static int offered(const Desk *desk) {
    if (waiting(desk))
        return desk->paused ? RESUME : PAUSE;
    const StageRun *send = &desk->stages[SEND];
    return !send->current && send->attempts[0].outcome == REFUSED ? RETRY : 0;
}

// Returns 1 for a new proposal, 0 for no effect and -1 for an invalid event.
static int step(Desk *desk, uint32_t event, uint32_t value, const uint8_t *cursor) {
    StageRun *send = &desk->stages[SEND];
    switch (event) {
    case INIT:
        desk->version = 1;
        break;
    case OBSERVE:
        if (value < IDLE || value > OFFLINE)
            return -1;
        desk->observed = value;
        break;
    case WAKE:
        if (!eligible(desk))
            break;
        for (int id = 0; id < TASK_COUNT; ++id) {
            StageRun *stage = &desk->stages[id];
            Attempt *attempt = &stage->attempts[stage->current];
            if (!ready(desk, id) || attempt->outcome != QUEUED)
                continue;
            for (int i = 0; i < 4; ++i)
                attempt->observed_cursor[i] = cursor[i];
            if (id == SEND) {
                attempt->outcome = PENDING;
                return 1;
            }
            attempt->outcome = DONE;
        }
        break;
    case RECEIPT:
        if (value < 1 || value > 3 || send->attempts[send->current].outcome != PENDING)
            return -1;
        send->attempts[send->current].outcome = value == 1   ? ACCEPTED
                                                : value == 2 ? REFUSED
                                                             : UNKNOWN;
        break;
    case ACTION:
        if (!value || value != (uint32_t)offered(desk))
            return -1;
        if (value == RETRY)
            send->current = 1;
        else
            desk->paused = value == PAUSE;
        break;
    default:
        return -1;
    }
    return 0;
}

static const char hex[] = "0123456789abcdef";

static int decode(const uint8_t *state, Desk *desk) {
    uint8_t *bytes = (uint8_t *)desk;
    for (unsigned i = 0; i < 2 * sizeof(Desk); ++i) {
        uint8_t c = state[i];
        if (c >= '0' && c <= '9')
            c -= '0';
        else if (c >= 'a' && c <= 'f')
            c -= 'a' - 10;
        else
            return 0;
        bytes[i / 2] = (i % 2 ? bytes[i / 2] << 4 : 0) | c;
    }
    const StageRun *prepare = &desk->stages[PREPARE], *send = &desk->stages[SEND];
    if (desk->version != 1 || desk->observed > OFFLINE || desk->paused > 1 || prepare->current ||
        prepare->attempts[0].outcome > DONE || prepare->attempts[1].outcome || send->current > 1 ||
        (send->current && send->attempts[0].outcome != REFUSED) ||
        (!send->current && send->attempts[1].outcome))
        return 0;
    uint8_t outcome = send->attempts[send->current].outcome;
    if (outcome == QUEUED)
        return ready(desk, SEND) == send->current;
    return !desk->paused && ready(desk, SEND) && outcome >= PENDING && outcome <= UNKNOWN;
}

// All display strings below are fixed, JSON-safe literals. No session text enters the guest.
typedef struct {
    char *data;
    uint32_t length, capacity;
} Output;

static void put(Output *out, char c) {
    if (out->length < out->capacity)
        out->data[out->length] = c;
    ++out->length;
}

static void append(Output *out, const char *text) {
    while (*text)
        put(out, *text++);
}

static void row(Output *out, const char *label, const char *value) {
    append(out, "{\"label\":\"");
    append(out, label);
    append(out, "\",\"value\":\"");
    append(out, value);
    append(out, "\"}");
}

static void render(Output *out, const Desk *desk, int propose) {
    static const char *const status[] = {"Waiting for status", "Idle", "Busy", "Offline"};
    static const char *const outcome[] = {"Queued",   "Done",    "Awaiting receipt",
                                          "Accepted", "Refused", "Unknown"};
    const StageRun *send = &desk->stages[SEND];
    int action = offered(desk);
    append(out, "{\"state\":\"");
    for (unsigned i = 0; i < sizeof(Desk); ++i) {
        uint8_t byte = ((const uint8_t *)desk)[i];
        put(out, hex[byte >> 4]);
        put(out, hex[byte & 15]);
    }
    append(out, "\",\"wakeMs\":");
    append(out, eligible(desk) ? "50" : "null");
    append(out, ",\"page\":{\"title\":\"Shift desk\",\"rows\":[");
    for (int id = 0; id < TASK_COUNT; ++id) {
        const StageRun *stage = &desk->stages[id];
        if (id)
            put(out, ',');
        row(out, tasks[id].label,
            ready(desk, id) ? outcome[stage->attempts[stage->current].outcome] : "Blocked");
    }
    append(out, ",");
    row(out, "Send attempt", send->current ? "2 of 2" : "1 of 2");
    if (send->current) {
        put(out, ',');
        row(out, "Previous attempt", outcome[send->attempts[0].outcome]);
    }
    append(out, "],\"actions\":[");
    if (action == PAUSE)
        append(out, "{\"id\":1,\"label\":\"Pause\"}");
    if (action == RETRY)
        append(out, "{\"id\":3,\"label\":\"Retry\"}");
    append(out, "]},\"tab\":{\"title\":\"Shift handoff\",\"rows\":[");
    row(out, "Session", status[desk->observed]);
    put(out, ',');
    row(out, "Handoff", desk->paused ? "Paused" : outcome[send->attempts[send->current].outcome]);
    append(out, "],\"actions\":[");
    if (action == RESUME)
        append(out, "{\"id\":2,\"label\":\"Resume\"}");
    append(out, "]},\"intent\":");
    append(out, propose ? "{\"text\":\"Please review the shift brief.\"}}" : "null}");
}

static uint32_t le32(const uint8_t *bytes) {
    return bytes[0] | (uint32_t)bytes[1] << 8 | (uint32_t)bytes[2] << 16 | (uint32_t)bytes[3] << 24;
}

int zerus_step_v1(const uint8_t *input, uint32_t length, char *output, uint32_t capacity) {
    if (length < 16 || le32(input) != length - 16)
        return 0;
    uint32_t event = le32(input + 4);
    Desk desk = {0};
    if (event == INIT ? length != 16
                      : length != 16 + 2 * sizeof(Desk) || !decode(input + 16, &desk))
        return 0;
    int propose = step(&desk, event, le32(input + 8), input + 12);
    if (propose < 0)
        return 0;
    Output out = {output, 0, capacity};
    render(&out, &desk, propose);
    return out.length <= capacity ? (int)out.length : 0;
}
