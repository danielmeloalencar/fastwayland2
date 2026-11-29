/*
 * Shim mínimo do spike M0-10: WPE WebKit 2.0 em processo com backend FDO SHM.
 *
 * Reescrito a partir da API pública dos headers do sistema; nenhum código do
 * projeto de referência (GPL-3.0) foi copiado. O compositor não é tocado: este
 * spike mede o custo da hipótese A antes de decidir se a integração dmabuf
 * vale a pena em M1-03.
 */

#include <glib.h>
#include <stdint.h>
#include <stdio.h>
#include <time.h>
#include <wpe/fdo.h>
#include <wpe/unstable/fdo-shm.h>
#include <wpe/webkit.h>

typedef struct {
    FILE *frames;
    struct wpe_view_backend_exportable_fdo *exportable;
    uint64_t count;
} FwWpeData;

static uint64_t fw_now_ms(void) {
    struct timespec ts;
    clock_gettime(CLOCK_MONOTONIC, &ts);
    return (uint64_t)ts.tv_sec * 1000 + (uint64_t)ts.tv_nsec / 1000000;
}

static void fw_export_shm_buffer(void *userdata,
                                 struct wpe_fdo_shm_exported_buffer *buffer) {
    FwWpeData *data = (FwWpeData *)userdata;
    fprintf(data->frames, "%llu\n", (unsigned long long)fw_now_ms());
    fflush(data->frames);
    data->count++;
    wpe_view_backend_exportable_fdo_dispatch_release_shm_exported_buffer(
        data->exportable, buffer);
    /* Sem frame_complete o WPE pinta apenas o primeiro quadro. */
    wpe_view_backend_exportable_fdo_dispatch_frame_complete(data->exportable);
}

static gboolean fw_stop(gpointer userdata) {
    g_main_loop_quit((GMainLoop *)userdata);
    return FALSE;
}

int fw_wpe_run(const char *html, uint32_t width, uint32_t height,
               int duration_sec, const char *frames_path) {
    FILE *frames = fopen(frames_path, "w");
    if (!frames)
        return 1;

    FwWpeData data = {frames, NULL, 0};
    wpe_fdo_initialize_shm();

    static const struct wpe_view_backend_exportable_fdo_client client = {
        .export_shm_buffer = fw_export_shm_buffer,
    };
    data.exportable =
        wpe_view_backend_exportable_fdo_create(&client, &data, width, height);
    if (!data.exportable) {
        fclose(frames);
        return 2;
    }

    struct wpe_view_backend *backend =
        wpe_view_backend_exportable_fdo_get_view_backend(data.exportable);
    wpe_view_backend_dispatch_set_size(backend, width, height);

    WebKitWebViewBackend *view_backend =
        webkit_web_view_backend_new(backend, NULL, NULL);
    WebKitWebView *view = WEBKIT_WEB_VIEW(webkit_web_view_new(view_backend));
    webkit_web_view_load_html(view, html, NULL);

    GMainLoop *loop = g_main_loop_new(NULL, FALSE);
    g_timeout_add_seconds((guint)duration_sec, fw_stop, loop);
    g_main_loop_run(loop);

    g_main_loop_unref(loop);
    /* O WebKitWebViewBackend assina a destruição do exportable; destruí-lo
     * aqui também causava double-free no teardown do WPE 2.0. */
    g_object_unref(view);
    fclose(frames);
    return 0;
}
