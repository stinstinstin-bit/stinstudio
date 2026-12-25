#include <stdint.h>
#include <stdbool.h>
#include <stdlib.h>
#include <string.h>
#include <stdio.h>
#include <math.h>

typedef struct { uint32_t major, minor, revision; } clap_version_t;
typedef uint32_t clap_id;

typedef struct clap_host clap_host_t;
typedef struct clap_plugin clap_plugin_t;
typedef struct clap_plugin_descriptor clap_plugin_descriptor_t;
typedef struct clap_plugin_factory clap_plugin_factory_t;

typedef struct {
    clap_version_t clap_version;
    bool (*init)(const char *plugin_path);
    void (*deinit)(void);
    const void *(*get_factory)(const char *factory_id);
} clap_plugin_entry_t;

struct clap_plugin_descriptor {
    clap_version_t clap_version;
    const char *id;
    const char *name;
    const char *vendor;
    const char *url;
    const char *manual_url;
    const char *support_url;
    const char *version;
    const char *description;
    const char *const *features;
};

struct clap_plugin_factory {
    uint32_t (*get_plugin_count)(const clap_plugin_factory_t *factory);
    const clap_plugin_descriptor_t *(*get_plugin_descriptor)(const clap_plugin_factory_t *factory, uint32_t index);
    const clap_plugin_t *(*create_plugin)(const clap_plugin_factory_t *factory, const clap_host_t *host, const char *plugin_id);
};

typedef struct {
    uint32_t size;
    uint32_t time;
    uint16_t space_id;
    uint16_t type;
    uint32_t flags;
} clap_event_header_t;

typedef struct {
    clap_event_header_t header;
    int32_t note_id;
    int16_t port_index;
    int16_t channel;
    int16_t key;
    double velocity;
} clap_event_note_t;

typedef struct {
    clap_event_header_t header;
    clap_id param_id;
    void *cookie;
    int32_t note_id;
    int16_t port_index;
    int16_t channel;
    int16_t key;
    double value;
} clap_event_param_value_t;

typedef struct clap_input_events {
    void *ctx;
    uint32_t (*size)(const struct clap_input_events *list);
    const clap_event_header_t *(*get)(const struct clap_input_events *list, uint32_t index);
} clap_input_events_t;

typedef struct clap_output_events {
    void *ctx;
    bool (*try_push)(const struct clap_output_events *list, const clap_event_header_t *event);
} clap_output_events_t;

typedef struct {
    float **data32;
    double **data64;
    uint32_t channel_count;
    uint32_t latency;
    uint64_t constant_mask;
} clap_audio_buffer_t;

typedef struct {
    int64_t steady_time;
    uint32_t frames_count;
    const void *transport;
    const clap_audio_buffer_t *audio_inputs;
    clap_audio_buffer_t *audio_outputs;
    uint32_t audio_inputs_count;
    uint32_t audio_outputs_count;
    const clap_input_events_t *in_events;
    const clap_output_events_t *out_events;
} clap_process_t;

struct clap_plugin {
    const clap_plugin_descriptor_t *desc;
    void *plugin_data;
    bool (*init)(const clap_plugin_t *plugin);
    void (*destroy)(const clap_plugin_t *plugin);
    bool (*activate)(const clap_plugin_t *plugin, double sample_rate, uint32_t min_frames, uint32_t max_frames);
    void (*deactivate)(const clap_plugin_t *plugin);
    bool (*start_processing)(const clap_plugin_t *plugin);
    void (*stop_processing)(const clap_plugin_t *plugin);
    void (*reset)(const clap_plugin_t *plugin);
    int32_t (*process)(const clap_plugin_t *plugin, const clap_process_t *process);
    const void *(*get_extension)(const clap_plugin_t *plugin, const char *id);
    void (*on_main_thread)(const clap_plugin_t *plugin);
};

typedef struct {
    clap_id id;
    uint32_t flags;
    void *cookie;
    char name[256];
    char module[1024];
    double min_value;
    double max_value;
    double default_value;
} clap_param_info_t;

typedef struct {
    uint32_t (*count)(const clap_plugin_t *plugin);
    bool (*get_info)(const clap_plugin_t *plugin, uint32_t index, clap_param_info_t *info);
    bool (*get_value)(const clap_plugin_t *plugin, clap_id id, double *out_value);
    bool (*value_to_text)(const clap_plugin_t *plugin, clap_id id, double value, char *buf, uint32_t cap);
    bool (*text_to_value)(const clap_plugin_t *plugin, clap_id id, const char *text, double *out_value);
    void (*flush)(const clap_plugin_t *plugin, const clap_input_events_t *in, const clap_output_events_t *out);
} clap_plugin_params_t;

typedef struct clap_istream {
    void *ctx;
    int64_t (*read)(const struct clap_istream *stream, void *buffer, uint64_t size);
} clap_istream_t;

typedef struct clap_ostream {
    void *ctx;
    int64_t (*write)(const struct clap_ostream *stream, const void *buffer, uint64_t size);
} clap_ostream_t;

typedef struct {
    bool (*save)(const clap_plugin_t *plugin, const clap_ostream_t *stream);
    bool (*load)(const clap_plugin_t *plugin, const clap_istream_t *stream);
} clap_plugin_state_t;

typedef struct {
    uint32_t (*get)(const clap_plugin_t *plugin);
} clap_plugin_latency_t;

typedef struct {
    clap_id id;
    char name[256];
    uint32_t flags;
    uint32_t channel_count;
    const char *port_type;
    clap_id in_place_pair;
} clap_audio_port_info_t;

typedef struct {
    uint32_t (*count)(const clap_plugin_t *plugin, bool is_input);
    bool (*get)(const clap_plugin_t *plugin, uint32_t index, bool is_input, clap_audio_port_info_t *info);
} clap_plugin_audio_ports_t;

/* --- Shared state --- */
typedef struct {
    clap_plugin_t plugin;
    bool is_synth;
    double sample_rate;
    double gain; /* 0..2 for fx, 0..1 for synth */
    bool note_active;
    int active_key;
    double phase;
} test_inst_t;

static uint32_t params_count(const clap_plugin_t *p) { (void)p; return 1; }
static bool params_get_info(const clap_plugin_t *p, uint32_t idx, clap_param_info_t *info) {
    if (idx != 0) return false;
    test_inst_t *st = (test_inst_t *)p->plugin_data;
    memset(info, 0, sizeof(*info));
    info->id = 1;
    info->flags = 1 << 5; /* automatable */
    strncpy(info->name, st->is_synth ? "Level" : "Gain", sizeof(info->name) - 1);
    info->min_value = 0.0;
    info->max_value = st->is_synth ? 1.0 : 2.0;
    info->default_value = st->is_synth ? 0.5 : 1.0;
    return true;
}
static bool params_get_value(const clap_plugin_t *p, clap_id id, double *out) {
    if (id != 1) return false;
    test_inst_t *st = (test_inst_t *)p->plugin_data;
    *out = st->gain;
    return true;
}
static bool params_v2t(const clap_plugin_t *p, clap_id id, double v, char *buf, uint32_t cap) {
    (void)p;
    if (id != 1) return false;
    snprintf(buf, cap, "%.2fx", v);
    return true;
}
static void params_flush(const clap_plugin_t *p, const clap_input_events_t *in, const clap_output_events_t *out) {
    (void)out;
    test_inst_t *st = (test_inst_t *)p->plugin_data;
    if (!in) return;
    uint32_t n = in->size(in);
    for (uint32_t i = 0; i < n; i++) {
        const clap_event_header_t *h = in->get(in, i);
        if (h->space_id == 0 && h->type == 5) {
            const clap_event_param_value_t *ev = (const clap_event_param_value_t *)h;
            if (ev->param_id == 1) st->gain = ev->value;
        }
    }
}
static const clap_plugin_params_t EXT_PARAMS = {
    params_count, params_get_info, params_get_value, params_v2t, NULL, params_flush
};

static bool state_save(const clap_plugin_t *p, const clap_ostream_t *s) {
    test_inst_t *st = (test_inst_t *)p->plugin_data;
    return s->write(s, &st->gain, sizeof(double)) == (int64_t)sizeof(double);
}
static bool state_load(const clap_plugin_t *p, const clap_istream_t *s) {
    test_inst_t *st = (test_inst_t *)p->plugin_data;
    double g = 0.0;
    if (s->read(s, &g, sizeof(double)) != (int64_t)sizeof(double)) return false;
    st->gain = g;
    return true;
}
static const clap_plugin_state_t EXT_STATE = { state_save, state_load };

static uint32_t latency_get(const clap_plugin_t *p) {
    test_inst_t *st = (test_inst_t *)p->plugin_data;
    return st->is_synth ? 0 : 64;
}
static const clap_plugin_latency_t EXT_LATENCY = { latency_get };

static uint32_t ap_count(const clap_plugin_t *p, bool is_input) {
    test_inst_t *st = (test_inst_t *)p->plugin_data;
    if (is_input && st->is_synth) return 0;
    return 1;
}
static bool ap_get(const clap_plugin_t *p, uint32_t index, bool is_input, clap_audio_port_info_t *info) {
    test_inst_t *st = (test_inst_t *)p->plugin_data;
    if (index != 0 || (is_input && st->is_synth)) return false;
    memset(info, 0, sizeof(*info));
    info->id = is_input ? 0 : 1;
    strncpy(info->name, is_input ? "In" : "Out", sizeof(info->name) - 1);
    info->flags = 1;
    info->channel_count = 2;
    info->port_type = "stereo";
    info->in_place_pair = UINT32_MAX;
    return true;
}
static const clap_plugin_audio_ports_t EXT_AUDIO_PORTS = { ap_count, ap_get };

static bool p_init(const clap_plugin_t *p) { (void)p; return true; }
static void p_destroy(const clap_plugin_t *p) { free(p->plugin_data); }
static bool p_activate(const clap_plugin_t *p, double sr, uint32_t mn, uint32_t mx) {
    (void)mn; (void)mx;
    test_inst_t *st = (test_inst_t *)p->plugin_data;
    st->sample_rate = sr;
    return true;
}
static void p_deactivate(const clap_plugin_t *p) { (void)p; }
static bool p_start(const clap_plugin_t *p) { (void)p; return true; }
static void p_stop(const clap_plugin_t *p) { (void)p; }
static void p_reset(const clap_plugin_t *p) {
    test_inst_t *st = (test_inst_t *)p->plugin_data;
    st->note_active = false;
    st->phase = 0.0;
}
static int32_t p_process(const clap_plugin_t *p, const clap_process_t *proc) {
    test_inst_t *st = (test_inst_t *)p->plugin_data;
    if (proc->in_events) {
        uint32_t n = proc->in_events->size(proc->in_events);
        for (uint32_t i = 0; i < n; i++) {
            const clap_event_header_t *h = proc->in_events->get(proc->in_events, i);
            if (h->space_id != 0) continue;
            if (h->type == 5) {
                const clap_event_param_value_t *ev = (const clap_event_param_value_t *)h;
                if (ev->param_id == 1) st->gain = ev->value;
            } else if (h->type == 0) {
                const clap_event_note_t *ev = (const clap_event_note_t *)h;
                st->note_active = true;
                st->active_key = ev->key;
            } else if (h->type == 1) {
                const clap_event_note_t *ev = (const clap_event_note_t *)h;
                if (ev->key == st->active_key) st->note_active = false;
            }
        }
    }
    if (!st->is_synth) {
        if (proc->audio_inputs_count > 0 && proc->audio_outputs_count > 0) {
            float g = (float)st->gain;
            for (uint32_t ch = 0; ch < 2; ch++) {
                float *in = proc->audio_inputs[0].data32[ch];
                float *out = proc->audio_outputs[0].data32[ch];
                for (uint32_t f = 0; f < proc->frames_count; f++) out[f] = in[f] * g;
            }
        }
    } else if (proc->audio_outputs_count > 0) {
        float *out_l = proc->audio_outputs[0].data32[0];
        float *out_r = proc->audio_outputs[0].data32[1];
        double freq = 440.0 * pow(2.0, ((double)st->active_key - 69.0) / 12.0);
        double inc = 2.0 * 3.14159265358979323846 * freq / (st->sample_rate > 0 ? st->sample_rate : 48000.0);
        for (uint32_t f = 0; f < proc->frames_count; f++) {
            float s = st->note_active ? (float)(sin(st->phase) * st->gain) : 0.0f;
            if (st->note_active) st->phase += inc;
            out_l[f] = s;
            out_r[f] = s;
        }
    }
    return 1; /* CLAP_PROCESS_CONTINUE */
}
static const void *p_get_ext(const clap_plugin_t *p, const char *id) {
    (void)p;
    if (strcmp(id, "clap.params") == 0) return &EXT_PARAMS;
    if (strcmp(id, "clap.state") == 0) return &EXT_STATE;
    if (strcmp(id, "clap.latency") == 0) return &EXT_LATENCY;
    if (strcmp(id, "clap.audio-ports") == 0) return &EXT_AUDIO_PORTS;
    return NULL;
}
static void p_on_main(const clap_plugin_t *p) { (void)p; }

static const char *FX_FEATURES[] = { "audio-effect", "utility", NULL };
static const char *SYNTH_FEATURES[] = { "instrument", "synthesizer", NULL };

static const clap_plugin_descriptor_t DESCS[2] = {
    {
        { 1, 2, 2 },
        "org.synkopa.test.gain",
        "Test Gain",
        "StinStudio Test",
        "", "", "", "1.0.0", "Gain effect",
        FX_FEATURES
    },
    {
        { 1, 2, 2 },
        "org.synkopa.test.synth",
        "Test Synth",
        "StinStudio Test",
        "", "", "", "1.0.0", "Sine synth",
        SYNTH_FEATURES
    }
};

static uint32_t f_count(const clap_plugin_factory_t *f) { (void)f; return 2; }
static const clap_plugin_descriptor_t *f_desc(const clap_plugin_factory_t *f, uint32_t i) {
    (void)f;
    return i < 2 ? &DESCS[i] : NULL;
}
static const clap_plugin_t *f_create(const clap_plugin_factory_t *f, const clap_host_t *host, const char *id) {
    (void)f; (void)host;
    int idx = -1;
    if (strcmp(id, DESCS[0].id) == 0) idx = 0;
    else if (strcmp(id, DESCS[1].id) == 0) idx = 1;
    if (idx < 0) return NULL;
    test_inst_t *st = (test_inst_t *)calloc(1, sizeof(test_inst_t));
    st->is_synth = (idx == 1);
    st->sample_rate = 48000.0;
    st->gain = st->is_synth ? 0.5 : 1.0;
    st->plugin.desc = &DESCS[idx];
    st->plugin.plugin_data = st;
    st->plugin.init = p_init;
    st->plugin.destroy = p_destroy;
    st->plugin.activate = p_activate;
    st->plugin.deactivate = p_deactivate;
    st->plugin.start_processing = p_start;
    st->plugin.stop_processing = p_stop;
    st->plugin.reset = p_reset;
    st->plugin.process = p_process;
    st->plugin.get_extension = p_get_ext;
    st->plugin.on_main_thread = p_on_main;
    return &st->plugin;
}
static const clap_plugin_factory_t FACTORY = { f_count, f_desc, f_create };

static bool e_init(const char *path) { (void)path; return true; }
static void e_deinit(void) {}
static const void *e_get_factory(const char *id) {
    if (strcmp(id, "clap.plugin-factory") == 0) return &FACTORY;
    return NULL;
}

__attribute__((visibility("default")))
const clap_plugin_entry_t clap_entry = {
    { 1, 2, 2 },
    e_init,
    e_deinit,
    e_get_factory
};
