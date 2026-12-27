/* noxen-app: a site as an app of its own.
 *
 *   noxen-app instagram
 *
 * One small program for all of them: its own window, its own account, its own
 * place on the home. No address bar, no tabs, no script engine beside the
 * page's: what is left is the page and WebKit. The interface stops the whole
 * process group in the background, so an app that is not on screen costs no
 * processor at all.
 *
 * SPDX-License-Identifier: GPL-3.0-or-later
 */
#include <glib-unix.h>
#include <glib/gstdio.h>
#include <gtk/gtk.h>
#include <signal.h>
#include <stdio.h>
#include <string.h>
#include <sys/stat.h>
#include <webkit/webkit.h>

/* The page made for phones is the light one. WhatsApp and Messenger only
 * exist as computer pages */
#define UA_PHONE "Mozilla/5.0 (Linux; Android 10; K) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/142.0.0.0 Mobile Safari/537.36"
#define UA_DESK "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/142.0.0.0 Safari/537.36"

typedef struct {
	const char *id, *name, *url;
	const char *hosts;   /* its own sites, the sign-in ones too */
	gboolean desk;
	const char *a, *b;   /* its two colours: the first screen */
} Site;

static const Site SITES[] = {
	{ "instagram", "Instagram", "https://www.instagram.com/", "instagram.com facebook.com", FALSE, "#ff7a45", "#c2309b" },
	{ "facebook", "Facebook", "https://m.facebook.com/", "facebook.com fb.com", FALSE, "#4c8dff", "#1552d6" },
	{ "messenger", "Messenger", "https://www.facebook.com/messages/", "facebook.com messenger.com fb.com", TRUE, "#38b6ff", "#7a3cff" },
	{ "whatsapp", "WhatsApp", "https://web.whatsapp.com/", "whatsapp.com", TRUE, "#4be08a", "#0f9d58" },
	{ "telegram", "Telegram", "https://web.telegram.org/k/", "telegram.org t.me", FALSE, "#5cc8ff", "#1f83d6" },
	{ "x", "X", "https://x.com/", "x.com twitter.com accounts.google.com appleid.apple.com", FALSE, "#6b7280", "#15181e" },
	{ "tiktok", "TikTok", "https://www.tiktok.com/", "tiktok.com accounts.google.com appleid.apple.com", FALSE, "#25d6d0", "#f0386b" },
	{ "reddit", "Reddit", "https://www.reddit.com/", "reddit.com accounts.google.com appleid.apple.com", FALSE, "#ff8a4c", "#e0390b" },
	{ "pinterest", "Pinterest", "https://www.pinterest.com/", "pinterest.com accounts.google.com", FALSE, "#ff5a6a", "#b80d24" },
};

/* What costs the most to draw and shows the least: blur behind bars, shadows.
 * And what makes a page feel like a page: scroll bars, the grey tap flash */
static const char CSS_LIGHT[] =
	"*,*::before,*::after{-webkit-backdrop-filter:none!important;backdrop-filter:none!important;"
	"box-shadow:none!important;text-shadow:none!important;-webkit-tap-highlight-color:transparent!important}"
	"::-webkit-scrollbar{display:none!important}";

/* VP9 and AV1 are drawn by the processor at a few frames a second here, H.264
 * by the video chip: the sites are told the first two are not known */
static const char JS_VIDEO[] =
	"(function(){var bad=/vp0?9|av01|av1|vp8/i;"
	"[window.MediaSource,window.ManagedMediaSource].forEach(function(M){if(!M||!M.isTypeSupported)return;"
	"var f=M.isTypeSupported.bind(M);M.isTypeSupported=function(t){return bad.test(t)?false:f(t)}});"
	"var c=HTMLMediaElement.prototype.canPlayType;"
	"HTMLMediaElement.prototype.canPlayType=function(t){return bad.test(t)?'':c.call(this,t)}})();";

static const char JS_SEEN[] =
	"(function(){var all=document.getElementsByTagName('*'),im=document.images,n=0,was=-1;"
	"function look(){var k=0;for(var i=0;i<im.length&&i<60;i++)if(im[i].complete&&im[i].naturalWidth)k++;"
	"var v=Math.min(all.length,1048575)*2048+k*2+(window.scrollY>8?1:0);"
	"if(v!==was){was=v;webkit.messageHandlers.seen.postMessage(v)}"
	"n++;setTimeout(look,n<60?200:3000)}look()})();";

/* Advertising and measuring networks: not fetched, not run, not drawn */
static const char *BLOCK[] = {
	"doubleclick\\.net", "googlesyndication\\.com", "googleadservices\\.com", "google-analytics\\.com",
	"googletagmanager\\.com", "googletagservices\\.com", "amazon-adsystem\\.com", "adnxs\\.com", "criteo\\.com",
	"criteo\\.net", "taboola\\.com", "outbrain\\.com", "scorecardresearch\\.com", "quantserve\\.com", "moatads\\.com",
	"rubiconproject\\.com", "pubmatic\\.com", "openx\\.net", "adsrvr\\.org", "hotjar\\.com", "mixpanel\\.com",
	"segment\\.io", "branch\\.io", "bidswitch\\.net", "chartbeat\\.com", "newrelic\\.com", "nr-data\\.net",
	"optimizely\\.com", "demdex\\.net", "omtrdc\\.net", "2mdn\\.net", "app-measurement\\.com", "appsflyer\\.com",
};

static const Site *site;
static GtkWidget *window, *stack, *cover, *cover_text, *cover_again, *cover_spin;
static WebKitNetworkSession *session;
static WebKitWebContext *context;
static WebKitUserContentManager *content;
static gboolean gpu, uncovered;

/* the page as it was last seen, shown at once while the real one loads */
static GtkWidget *last_pic;
static GThread *last_reader;
static int seen_els, seen_imgs, seen_top, want_els, want_imgs;
static gint64 loading_since, touched_at, kept_at;

static WebKitWebView *add_view(WebKitWebView *from);
static WebKitWebView *top_view(void);
static void uncover(void);

/* ---- the screen stays on while something plays ---- */

static char *keep_file(void)
{
	return g_build_filename(g_get_user_runtime_dir(), "noxen-inhibit", NULL);
}

static void keep_screen(gboolean on)
{
	static gboolean was;
	if (on == was)
		return;
	was = on;
	g_autofree char *f = keep_file();
	if (on)
		g_file_set_contents(f, "app\n", -1, NULL);
	else
		g_unlink(f);
}

static void on_audio(WebKitWebView *v, GParamSpec *p, gpointer d)
{
	(void)p, (void)d;
	keep_screen(webkit_web_view_is_playing_audio(v));
}

/* ---- the first screen: ours, until the site has drawn something ---- */

static gboolean fade(GtkWidget *w, GdkFrameClock *c, gpointer d)
{
	static gint64 from;
	(void)d;
	/* something to say came up meanwhile */
	if (!uncovered) {
		from = 0;
		return G_SOURCE_REMOVE;
	}
	gint64 now = gdk_frame_clock_get_frame_time(c);
	if (!from || gtk_widget_get_opacity(w) > 0.999)
		from = now;
	double t = CLAMP((now - from) / 260000.0, 0, 1);
	gtk_widget_set_opacity(w, MIN(0.998, (1 - t) * (1 - t)));
	if (t < 1)
		return G_SOURCE_CONTINUE;
	from = 0;
	gtk_widget_set_opacity(w, 0);
	gtk_widget_set_visible(w, FALSE);
	return G_SOURCE_REMOVE;
}

/* no frames came to fade with (screen off, window behind another): the first
   screen must not stay on top of a page that is there (25/12) */
static gboolean gone(gpointer d)
{
	(void)d;
	if (uncovered)
		gtk_widget_set_visible(cover, FALSE);
	return G_SOURCE_REMOVE;
}

static void uncover(void)
{
	if (uncovered)
		return;
	uncovered = TRUE;
#ifdef NOXEN_DIAG
	g_printerr("diag %s page shown %d ms after its start, %d elements %d pictures, wanted %d %d\n", site->id, (int)((g_get_monotonic_time() - loading_since) / 1000), seen_els, seen_imgs, want_els, want_imgs);
#endif
	gtk_spinner_stop(GTK_SPINNER(cover_spin));
	gtk_widget_set_can_target(cover, FALSE);
	gtk_widget_add_tick_callback(cover, fade, NULL, NULL);
	g_timeout_add(700, gone, NULL);
}

static void cover_says(const char *text)
{
	gboolean wrong = text != NULL;
	if (wrong && last_pic)
		gtk_widget_set_visible(last_pic, FALSE);
	uncovered = FALSE;
	gtk_widget_set_opacity(cover, 1);
	gtk_widget_set_visible(cover, TRUE);
	gtk_widget_set_can_target(cover, TRUE);
	gtk_label_set_text(GTK_LABEL(cover_text), wrong ? text : "");
	gtk_widget_set_visible(cover_again, wrong);
	gtk_widget_set_visible(cover_spin, !wrong);
	if (wrong)
		gtk_spinner_stop(GTK_SPINNER(cover_spin));
	else
		gtk_spinner_start(GTK_SPINNER(cover_spin));
}

/* ---- the last page ---- */

static char *last_file(const char *end)
{
	return g_strdup_printf("%s/noxen-last.%s", g_get_user_data_dir(), end);
}

static gpointer read_last(gpointer d)
{
	(void)d;
	g_autofree char *f = last_file("png");
	return gdk_texture_new_from_filename(f, NULL);
}

static gpointer write_last(gpointer t)
{
	g_autofree char *f = last_file("png"), *n = last_file("png.new");
	int old = umask(077);
	if (gdk_texture_save_to_png(t, n))
		g_rename(n, f);
	umask(old);
	g_object_unref(t);
	return NULL;
}

static void on_kept(GObject *o, GAsyncResult *r, gpointer d)
{
	(void)d;
	GdkTexture *t = webkit_web_view_get_snapshot_finish(WEBKIT_WEB_VIEW(o), r, NULL);
	if (!t)
		return;
	g_autofree char *n = last_file("txt"), *s = g_strdup_printf("%d %d", seen_els, seen_imgs);
	g_file_set_contents_full(n, s, -1, G_FILE_SET_CONTENTS_NONE, 0600, NULL);
	g_thread_unref(g_thread_new("keep", write_last, t));
}

/* taken while the finger rests, at the top of the page, once a minute at most
 * and only when something happened since the last one */
static gboolean keep_tick(gpointer v)
{
	gint64 now = g_get_monotonic_time();
	static int full;
	int h = gtk_widget_get_height(v);
	full = MAX(full, h);
	if (!uncovered || webkit_web_view_is_loading(v) || !gtk_widget_get_mapped(v) || GTK_WIDGET(top_view()) != v || h < full || seen_top > 8 || seen_els < 30)
		return G_SOURCE_CONTINUE;
	if (kept_at ? (touched_at < kept_at || now - kept_at < 60 * G_USEC_PER_SEC) : now - loading_since < 6 * G_USEC_PER_SEC)
		return G_SOURCE_CONTINUE;
	if (now - touched_at < 4 * G_USEC_PER_SEC)
		return G_SOURCE_CONTINUE;
	kept_at = now;
#ifdef NOXEN_DIAG
	g_printerr("diag kept at %d ms\n", (int)((now - loading_since) / 1000));
#endif
	webkit_web_view_get_snapshot(v, WEBKIT_SNAPSHOT_REGION_VISIBLE, WEBKIT_SNAPSHOT_OPTIONS_NONE, NULL, on_kept, NULL);
	return G_SOURCE_CONTINUE;
}

/* the page says how much of it is there: elements, pictures, how far down */
static void on_seen(WebKitUserContentManager *m, JSCValue *j, gpointer d)
{
	(void)m, (void)d;
	gint64 n = (gint64)jsc_value_to_double(j);
	seen_els = (int)(n >> 11);
	seen_imgs = (n >> 1) & 0x3ff;
#ifdef NOXEN_DIAG
	if (!seen_top != !(n & 1))
		g_printerr("diag scrolled %d at %d ms\n", (int)(n & 1), (int)((g_get_monotonic_time() - loading_since) / 1000));
#endif
	seen_top = n & 1 ? 100 : 0;
	if (uncovered || gtk_widget_get_visible(cover_again))
		return;
	gint64 up = g_get_monotonic_time() - loading_since;
	gboolean enough = want_els ? seen_els >= want_els * 6 / 10 && seen_imgs >= MIN(3, want_imgs / 3) : seen_els >= 60;
	if (enough || (seen_els >= 20 && up > 12 * G_USEC_PER_SEC))
		uncover();
}

static gboolean on_any(GtkEventControllerLegacy *c, GdkEvent *e, gpointer d)
{
	(void)c, (void)d;
	GdkEventType t = gdk_event_get_event_type(e);
	if (t == GDK_TOUCH_BEGIN || t == GDK_TOUCH_END || t == GDK_BUTTON_PRESS || t == GDK_BUTTON_RELEASE || t == GDK_KEY_PRESS || t == GDK_SCROLL)
		touched_at = g_get_monotonic_time();
	return GDK_EVENT_PROPAGATE;
}

static WebKitWebView *top_view(void)
{
	return WEBKIT_WEB_VIEW(gtk_stack_get_visible_child(GTK_STACK(stack)));
}

static void on_again(GtkButton *b, gpointer d)
{
	(void)b, (void)d;
	WebKitWebView *v = top_view();
	cover_says(NULL);
	const char *u = webkit_web_view_get_uri(v);
	webkit_web_view_load_uri(v, u && g_str_has_prefix(u, "http") ? u : site->url);
}

/* ---- pages ---- */

/* the host is one of the app's own, or under one */
static gboolean own_host(const char *uri)
{
	g_autoptr(GUri) u = g_uri_parse(uri, G_URI_FLAGS_NONE, NULL);
	const char *h = u ? g_uri_get_host(u) : NULL;
	if (!h)
		return TRUE;   /* about:, blob:, data: */
	g_auto(GStrv) own = g_strsplit(site->hosts, " ", -1);
	size_t n = strlen(h);
	for (char **o = own; *o; o++) {
		size_t m = strlen(*o);
		if (n >= m && !g_ascii_strcasecmp(h + n - m, *o) && (n == m || h[n - m - 1] == '.'))
			return TRUE;
	}
	return FALSE;
}

static gboolean is_first(WebKitWebView *v)
{
	return gtk_widget_get_first_child(stack) == GTK_WIDGET(v);
}

static gboolean drop_view(gpointer w)
{
	gtk_stack_remove(GTK_STACK(stack), GTK_WIDGET(w));
	g_object_unref(w);
	return G_SOURCE_REMOVE;
}

/* a page over the app's own (a link, a sign-in window) goes away */
static void close_view(WebKitWebView *v)
{
	if (is_first(v) || g_object_get_data(G_OBJECT(v), "closing"))
		return;
	g_object_set_data(G_OBJECT(v), "closing", GINT_TO_POINTER(1));
	gtk_stack_set_visible_child(GTK_STACK(stack), gtk_widget_get_prev_sibling(GTK_WIDGET(v)));
	webkit_web_view_stop_loading(v);
	/* once the slide is over */
	g_timeout_add(320, drop_view, g_object_ref(v));
}

static void go_back(void)
{
	WebKitWebView *v = top_view();
	if (webkit_web_view_can_go_back(v))
		webkit_web_view_go_back(v);
	else
		close_view(v);
}

static void on_load(WebKitWebView *v, WebKitLoadEvent e, gpointer d)
{
	(void)d;
	/* on top of the last page the real one has to have as much to show;
	   the page tells (on_seen) */
	if (e == WEBKIT_LOAD_FINISHED && is_first(v) && seen_els >= 60 && !want_els)
		uncover();
}

/* whatever a page is made of: nobody waits longer than this */
static gboolean long_enough(gpointer v)
{
	if (!uncovered && !gtk_widget_get_visible(cover_again) && !webkit_web_view_is_loading(v))
		uncover();
	return uncovered ? G_SOURCE_REMOVE : G_SOURCE_CONTINUE;
}

static gboolean on_failed(WebKitWebView *v, WebKitLoadEvent e, const char *uri, GError *err, gpointer d)
{
	(void)e, (void)d;
	/* another page was asked for, or a file went to Downloads */
	if (g_error_matches(err, WEBKIT_NETWORK_ERROR, WEBKIT_NETWORK_ERROR_CANCELLED) || g_error_matches(err, G_IO_ERROR, G_IO_ERROR_CANCELLED) || err->domain == WEBKIT_POLICY_ERROR)
		return FALSE;
	g_printerr("noxen-app: %s (%s %d) %s\n", err->message, g_quark_to_string(err->domain), err->code, uri);
	if (is_first(v))
		cover_says("No connection");
	else
		close_view(v);
	return TRUE;
}

static void on_died(WebKitWebView *v, WebKitWebProcessTerminationReason r, gpointer d)
{
	(void)d;
	g_printerr("noxen-app: the page's process ended (%d)\n", r);
	if (is_first(v))
		cover_says("The page closed to free memory");
	else
		close_view(v);
}

static gboolean on_policy(WebKitWebView *v, WebKitPolicyDecision *dec, WebKitPolicyDecisionType type, gpointer d)
{
	(void)d;
	if (type == WEBKIT_POLICY_DECISION_TYPE_RESPONSE) {
		WebKitResponsePolicyDecision *r = WEBKIT_RESPONSE_POLICY_DECISION(dec);
		const char *mime = webkit_uri_response_get_mime_type(webkit_response_policy_decision_get_response(r));
		if (webkit_response_policy_decision_is_main_frame_main_resource(r) && !webkit_response_policy_decision_is_mime_type_supported(r)
		    && !(mime && (g_str_has_prefix(mime, "video/") || g_str_has_prefix(mime, "audio/")))) {
			webkit_policy_decision_download(dec);
			return TRUE;
		}
		return FALSE;
	}
	if (type != WEBKIT_POLICY_DECISION_TYPE_NAVIGATION_ACTION)
		return FALSE;
	WebKitNavigationAction *a = webkit_navigation_policy_decision_get_navigation_action(WEBKIT_NAVIGATION_POLICY_DECISION(dec));
	const char *uri = webkit_uri_request_get_uri(webkit_navigation_action_get_request(a));
	if (!uri)
		return FALSE;
	/* "open in the app" links of phone pages: there is no such app, and the
	 * page would end in an error */
	if (!g_str_has_prefix(uri, "http") && !g_str_has_prefix(uri, "about:") && !g_str_has_prefix(uri, "blob:") && !g_str_has_prefix(uri, "data:")) {
		webkit_policy_decision_ignore(dec);
		return TRUE;
	}
	/* a link that leaves the app opens over it: Back comes home at once */
	if (is_first(v) && webkit_navigation_action_is_user_gesture(a) && !webkit_navigation_action_is_redirect(a)
	    && webkit_navigation_action_get_navigation_type(a) == WEBKIT_NAVIGATION_TYPE_LINK_CLICKED
	    && !webkit_navigation_action_get_frame_name(a) && !own_host(uri)) {
		g_autofree char *to = g_strdup(uri);
		webkit_policy_decision_ignore(dec);
		webkit_web_view_load_uri(add_view(NULL), to);
		return TRUE;
	}
	return FALSE;
}

static GtkWidget *on_create(WebKitWebView *v, WebKitNavigationAction *a, gpointer d)
{
	(void)a, (void)d;
	return GTK_WIDGET(add_view(v));
}

static void on_close(WebKitWebView *v, gpointer d)
{
	(void)d;
	close_view(v);
}

/* the menu only where it is of use: pasting, or copying what is selected */
static gboolean on_menu(WebKitWebView *v, WebKitContextMenu *m, WebKitHitTestResult *h, gpointer d)
{
	(void)v, (void)m, (void)d;
	return !(webkit_hit_test_result_context_is_editable(h) || webkit_hit_test_result_context_is_selection(h));
}

static gboolean on_permission(WebKitWebView *v, WebKitPermissionRequest *r, gpointer d)
{
	(void)v, (void)d;
	/* the camera, the microphone, the place, notifications: no */
	if (WEBKIT_IS_CLIPBOARD_PERMISSION_REQUEST(r))
		webkit_permission_request_allow(r);
	else
		webkit_permission_request_deny(r);
	return TRUE;
}

/* NOXEN Zero: started before it is asked for, this file says so. No sound
   until the shell takes it away, which is when the app is opened */
static gboolean held;
static GFileMonitor *hold_eye;

static char *hold_file(void)
{
	return g_build_filename(g_get_user_data_dir(), "noxen-hold", NULL);
}

static void hold_look(void)
{
	if (!held)
		return;
	g_autofree char *f = hold_file();
	if (g_file_test(f, G_FILE_TEST_EXISTS))
		return;
	held = FALSE;
	for (GtkWidget *c = gtk_widget_get_first_child(stack); c; c = gtk_widget_get_next_sibling(c))
		if (WEBKIT_IS_WEB_VIEW(c))
			webkit_web_view_set_is_muted(WEBKIT_WEB_VIEW(c), FALSE);
}

static void on_hold(GFileMonitor *m, GFile *a, GFile *b, GFileMonitorEvent e, gpointer d)
{
	(void)m, (void)a, (void)b, (void)e, (void)d;
	hold_look();
}

static gboolean hold_tick(gpointer d)
{
	(void)d;
	hold_look();
	return held ? G_SOURCE_CONTINUE : G_SOURCE_REMOVE;
}

static void hold_begin(void)
{
	g_autofree char *f = hold_file();
	/* watched first, then looked at: taken away in between is seen */
	g_autoptr(GFile) file = g_file_new_for_path(f);
	hold_eye = g_file_monitor_file(file, G_FILE_MONITOR_NONE, NULL, NULL);
	if (hold_eye)
		g_signal_connect(hold_eye, "changed", G_CALLBACK(on_hold), NULL);
	held = g_file_test(f, G_FILE_TEST_EXISTS);
	if (held)
		g_timeout_add(1000, hold_tick, NULL);
}

static WebKitWebView *add_view(WebKitWebView *from)
{
	WebKitWebView *v;
	if (from)
		v = g_object_new(WEBKIT_TYPE_WEB_VIEW, "related-view", from, "user-content-manager", content, NULL);
	else
		v = g_object_new(WEBKIT_TYPE_WEB_VIEW, "network-session", session, "web-context", context, "user-content-manager", content, NULL);
	WebKitSettings *s = webkit_web_view_get_settings(v);
	webkit_settings_set_user_agent(s, site->desk ? UA_DESK : UA_PHONE);
	/* WebKit has its own name for some sites, WhatsApp among them (an old
	   phone's: refused). Ours counts */
	if (strcmp(site->id, "whatsapp") == 0)
		webkit_settings_set_enable_site_specific_quirks(s, FALSE);
	webkit_settings_set_enable_smooth_scrolling(s, FALSE);
	webkit_settings_set_enable_webgl(s, FALSE);
	webkit_settings_set_enable_media_stream(s, FALSE);
	webkit_settings_set_enable_developer_extras(s, FALSE);
	/* these sites are one page that changes itself: old pages kept whole
	 * would be memory for nothing */
	webkit_settings_set_enable_page_cache(s, FALSE);
	webkit_settings_set_enable_back_forward_navigation_gestures(s, FALSE);
	webkit_settings_set_javascript_can_open_windows_automatically(s, TRUE);
	webkit_settings_set_hardware_acceleration_policy(s, gpu ? WEBKIT_HARDWARE_ACCELERATION_POLICY_ALWAYS : WEBKIT_HARDWARE_ACCELERATION_POLICY_NEVER);
	webkit_web_view_set_is_muted(v, held);
	GdkRGBA bg = { 0.043f, 0.047f, 0.071f, 1 };
	webkit_web_view_set_background_color(v, &bg);
	gtk_widget_set_hexpand(GTK_WIDGET(v), TRUE);
	gtk_widget_set_vexpand(GTK_WIDGET(v), TRUE);
	g_signal_connect(v, "load-changed", G_CALLBACK(on_load), NULL);
	g_signal_connect(v, "load-failed", G_CALLBACK(on_failed), NULL);
	g_signal_connect(v, "web-process-terminated", G_CALLBACK(on_died), NULL);
	g_signal_connect(v, "decide-policy", G_CALLBACK(on_policy), NULL);
	g_signal_connect(v, "create", G_CALLBACK(on_create), NULL);
	g_signal_connect(v, "close", G_CALLBACK(on_close), NULL);
	g_signal_connect(v, "context-menu", G_CALLBACK(on_menu), NULL);
	g_signal_connect(v, "permission-request", G_CALLBACK(on_permission), NULL);
	g_signal_connect(v, "notify::is-playing-audio", G_CALLBACK(on_audio), NULL);
	gtk_stack_add_child(GTK_STACK(stack), GTK_WIDGET(v));
	gtk_stack_set_visible_child(GTK_STACK(stack), GTK_WIDGET(v));
	return v;
}

/* ---- files ---- */

static gboolean on_destination(WebKitDownload *w, const char *name, gpointer d)
{
	(void)d;
	g_autofree char *dir = g_build_filename(g_get_home_dir(), "Downloads", NULL);
	g_mkdir_with_parents(dir, 0755);
	g_autofree char *base = g_path_get_basename(name && *name ? name : "file");
	g_autofree char *to = g_build_filename(dir, base, NULL);
	for (int i = 1; g_file_test(to, G_FILE_TEST_EXISTS) && i < 1000; i++) {
		g_free(to);
		g_autofree char *n = g_strdup_printf("%d-%s", i, base);
		to = g_build_filename(dir, n, NULL);
	}
	webkit_download_set_destination(w, to);
	return TRUE;
}

static void on_download(WebKitNetworkSession *s, WebKitDownload *w, gpointer d)
{
	(void)s, (void)d;
	g_signal_connect(w, "decide-destination", G_CALLBACK(on_destination), NULL);
}

/* ---- blocking ---- */

static char *rules(void)
{
	GString *r = g_string_new("[");
	for (size_t i = 0; i < G_N_ELEMENTS(BLOCK); i++) {
		g_autofree char *pat = g_strescape(BLOCK[i], NULL);
		g_string_append_printf(r, "%s{\"trigger\":{\"url-filter\":\"^https?://([^/]*\\\\.)?%s\",\"load-type\":[\"third-party\"]},\"action\":{\"type\":\"block\"}}", i ? "," : "", pat);
	}
	g_string_append(r, "]");
	return g_string_free(r, FALSE);
}

static void on_filter(GObject *o, GAsyncResult *res, gpointer d);

/* the rules made ready by an earlier start; made again only when missing */
static void on_filter_there(GObject *o, GAsyncResult *res, gpointer d)
{
	(void)d;
	WebKitUserContentFilter *f = webkit_user_content_filter_store_load_finish(WEBKIT_USER_CONTENT_FILTER_STORE(o), res, NULL);
	if (f) {
		webkit_user_content_manager_add_filter(content, f);
		webkit_user_content_filter_unref(f);
		g_object_unref(o);
		return;
	}
	g_autofree char *text = rules();
	g_autoptr(GBytes) b = g_bytes_new(text, strlen(text));
	webkit_user_content_filter_store_save(WEBKIT_USER_CONTENT_FILTER_STORE(o), "apps-1", b, NULL, on_filter, NULL);
}

static void on_filter(GObject *o, GAsyncResult *res, gpointer d)
{
	(void)d;
	g_autoptr(GError) e = NULL;
	WebKitUserContentFilter *f = webkit_user_content_filter_store_save_finish(WEBKIT_USER_CONTENT_FILTER_STORE(o), res, &e);
	if (f) {
		webkit_user_content_manager_add_filter(content, f);
		webkit_user_content_filter_unref(f);
	} else {
		g_printerr("noxen-app: filter: %s\n", e->message);
	}
	g_object_unref(o);
}

/* ---- the window ---- */

static gboolean on_key(GtkEventControllerKey *c, guint key, guint code, GdkModifierType mods, gpointer d)
{
	(void)c, (void)code, (void)d;
	/* the tablet's Back reaches an app as Alt+Left */
	if (key == GDK_KEY_Back || (key == GDK_KEY_Left && (mods & GDK_ALT_MASK))) {
		go_back();
		return TRUE;
	}
	return FALSE;
}

static GtkWidget *make_cover(void)
{
	g_autofree char *css = g_strdup_printf(
		"window{background:#0b0c12;}"
		".cover{background:radial-gradient(circle at 50%% 42%%,alpha(%s,.20),alpha(%s,0) 46%%),#0b0c12;}"
		".mark{min-width:112px;min-height:112px;border-radius:30px;background:linear-gradient(145deg,%s,%s);}"
		".letter{color:#fff;font-size:58px;font-weight:700;}"
		".name{color:#f2f3f7;font-size:26px;font-weight:700;margin-top:22px;}"
		".said{color:#9298a8;font-size:15px;margin-top:8px;}"
		".again{color:#0b0c12;background:#f2f3f7;border-radius:22px;border:none;box-shadow:none;padding:10px 26px;margin-top:22px;font-weight:600;}"
		"spinner{color:#9298a8;min-width:26px;min-height:26px;margin-top:22px;}",
		site->a, site->b, site->a, site->b);
	GtkCssProvider *p = gtk_css_provider_new();
	gtk_css_provider_load_from_string(p, css);
	gtk_style_context_add_provider_for_display(gdk_display_get_default(), GTK_STYLE_PROVIDER(p), GTK_STYLE_PROVIDER_PRIORITY_APPLICATION);
	g_object_unref(p);

	GtkWidget *box = gtk_box_new(GTK_ORIENTATION_VERTICAL, 0);
	gtk_widget_set_halign(box, GTK_ALIGN_CENTER);
	gtk_widget_set_valign(box, GTK_ALIGN_CENTER);
	/* the icon of the home, else the letter */
	g_autofree char *icon = g_strdup_printf("/usr/share/noxen/apps/%s.png", site->id);
	g_autofree char *mine = g_strdup_printf("%s/noxen-apps/%s.png", g_get_user_data_dir(), site->id);
	const char *at = g_file_test(mine, G_FILE_TEST_EXISTS) ? mine : g_file_test(icon, G_FILE_TEST_EXISTS) ? icon : NULL;
	GtkWidget *mark;
	if (at) {
		mark = gtk_image_new_from_file(at);
		gtk_image_set_pixel_size(GTK_IMAGE(mark), 112);
	} else {
		char l[2] = { site->name[0], 0 };
		mark = gtk_label_new(l);
		gtk_widget_add_css_class(mark, "mark");
		gtk_widget_add_css_class(mark, "letter");
	}
	gtk_widget_set_halign(mark, GTK_ALIGN_CENTER);
	gtk_box_append(GTK_BOX(box), mark);
	GtkWidget *name = gtk_label_new(site->name);
	gtk_widget_add_css_class(name, "name");
	gtk_box_append(GTK_BOX(box), name);
	cover_text = gtk_label_new("");
	gtk_widget_add_css_class(cover_text, "said");
	gtk_box_append(GTK_BOX(box), cover_text);
	cover_spin = gtk_spinner_new();
	gtk_widget_set_halign(cover_spin, GTK_ALIGN_CENTER);
	gtk_box_append(GTK_BOX(box), cover_spin);
	cover_again = gtk_button_new_with_label("Try again");
	gtk_widget_add_css_class(cover_again, "again");
	gtk_widget_set_halign(cover_again, GTK_ALIGN_CENTER);
	g_signal_connect(cover_again, "clicked", G_CALLBACK(on_again), NULL);
	gtk_box_append(GTK_BOX(box), cover_again);

	GtkWidget *mid = gtk_center_box_new();
	gtk_center_box_set_center_widget(GTK_CENTER_BOX(mid), box);
	gtk_widget_add_css_class(mid, "cover");
	GtkWidget *all = gtk_overlay_new();
	gtk_overlay_set_child(GTK_OVERLAY(all), mid);
	GdkTexture *t = last_reader ? g_thread_join(last_reader) : NULL;
	last_reader = NULL;
	if (t) {
		g_autofree char *n = last_file("txt"), *s = NULL;
		if (g_file_get_contents(n, &s, NULL, NULL))
			sscanf(s, "%d %d", &want_els, &want_imgs);
		last_pic = gtk_picture_new_for_paintable(GDK_PAINTABLE(t));
		gtk_picture_set_content_fit(GTK_PICTURE(last_pic), GTK_CONTENT_FIT_COVER);
		gtk_widget_set_valign(last_pic, GTK_ALIGN_FILL);
		gtk_overlay_add_overlay(GTK_OVERLAY(all), last_pic);
		g_object_unref(t);
	}
	return all;
}

#ifdef NOXEN_TEST
static void test_pic(GObject *o, GAsyncResult *r, gpointer d)
{
	(void)d;
	g_autoptr(GError) e = NULL;
	GdkTexture *t = webkit_web_view_get_snapshot_finish(WEBKIT_WEB_VIEW(o), r, &e);
	g_autofree char *f = g_strdup_printf("%s/noxen-t-%s.png", g_get_user_runtime_dir(), site->id);
	g_print("picture %s\n", t && gdk_texture_save_to_png(t, f) ? "saved" : e ? e->message : "none");
	exit(0);
}
static void test_js(GObject *o, GAsyncResult *r, gpointer d)
{
	(void)d;
	g_autoptr(GError) e = NULL;
	JSCValue *v = webkit_web_view_evaluate_javascript_finish(WEBKIT_WEB_VIEW(o), r, &e);
	g_autofree char *s = v ? jsc_value_to_string(v) : g_strdup(e->message);
	g_print("%s\n", s);
}
static gboolean test_tick(gpointer v)
{
	static int n;
	n++;
	if (n == 2 || n == 4 || n == 7) {
		/* the whole window as GTK draws it, our first screen and the GPU's
		   buffers included */
		GtkRoot *w = gtk_widget_get_root(v);
		GskRenderer *re = w ? gtk_native_get_renderer(GTK_NATIVE(w)) : NULL;
		int W = w ? gtk_widget_get_width(GTK_WIDGET(w)) : 0, H = w ? gtk_widget_get_height(GTK_WIDGET(w)) : 0;
		g_print("window %dx%d mapped %d drawn by %s\n", W, H, w && gtk_widget_get_mapped(GTK_WIDGET(w)), re ? G_OBJECT_TYPE_NAME(re) : "nobody");
		if (re && W && H) {
			g_autoptr(GdkPaintable) pa = gtk_widget_paintable_new(GTK_WIDGET(w));
			GtkSnapshot *sn = gtk_snapshot_new();
			gdk_paintable_snapshot(pa, sn, W, H);
			GskRenderNode *no = gtk_snapshot_free_to_node(sn);
			if (no) {
				g_autoptr(GdkTexture) te = gsk_renderer_render_texture(re, no, NULL);
				g_autofree char *f = g_strdup_printf("%s/noxen-w-%s-%d.png", g_get_user_runtime_dir(), site->id, n);
				g_print("window picture %d\n", gdk_texture_save_to_png(te, f));
				gsk_render_node_unref(no);
			}
		}
	}
	g_print("%ds %s progress %.2f loading %d uri %s title %s cover %s\n", n * 3, site->id, webkit_web_view_get_estimated_load_progress(v), webkit_web_view_is_loading(v), webkit_web_view_get_uri(v),
	        webkit_web_view_get_title(v), gtk_widget_get_visible(cover) ? gtk_label_get_text(GTK_LABEL(cover_text)) : "gone");
	if (n == 5)
		webkit_web_view_evaluate_javascript(v, "[navigator.userAgent.slice(-60),'sw '+('serviceWorker' in navigator),'idb '+typeof indexedDB,'wasm '+typeof WebAssembly,'subtle '+!!(window.crypto&&crypto.subtle),'locks '+('locks' in navigator),'storage '+!!navigator.storage,'opfs '+!!(navigator.storage&&navigator.storage.getDirectory),'bc '+typeof BroadcastChannel,'rtc '+typeof RTCPeerConnection,'mr '+typeof MediaRecorder,'notif '+typeof Notification,'audio '+typeof AudioContext,'worker '+typeof Worker,'sab '+typeof SharedArrayBuffer,'ls '+typeof localStorage,'mse '+typeof MediaSource,'offscreen '+typeof OffscreenCanvas,'ds '+typeof DecompressionStream,'ric '+typeof requestIdleCallback,'gl '+!!document.createElement('canvas').getContext('webgl')].join(' | ')+'\\n'+document.readyState+' nodes '+document.querySelectorAll('*').length+' text '+(document.body?document.body.innerText.replace(/\\s+/g,' ').slice(0,300):'none')+' size '+innerWidth+'x'+innerHeight", -1, NULL, NULL, NULL, test_js, NULL);
	if (n == 6)
		webkit_web_view_get_snapshot(v, WEBKIT_SNAPSHOT_REGION_VISIBLE, WEBKIT_SNAPSHOT_OPTIONS_NONE, NULL, test_pic, NULL);
	return n < 8;
}
static void test_begin(WebKitWebView *v)
{
	webkit_settings_set_enable_write_console_messages_to_stdout(webkit_web_view_get_settings(v), TRUE);
	setvbuf(stdout, NULL, _IOLBF, 0);
	g_timeout_add(3000, test_tick, v);
}
#endif

#ifdef NOXEN_DIAG
static void diag_title(GObject *o, GParamSpec *p, gpointer d)
{
	(void)p, (void)d;
	g_printerr("diag title %s\n", webkit_web_view_get_title(WEBKIT_WEB_VIEW(o)));
}

/* numbers only, no picture and no words of the page */
static gboolean diag_tick(gpointer v)
{
	static int n;
	n++;
	GtkRoot *w = gtk_widget_get_root(v);
	GskRenderer *re = w ? gtk_native_get_renderer(GTK_NATIVE(w)) : NULL;
	int W = w ? gtk_widget_get_width(GTK_WIDGET(w)) : 0, H = w ? gtk_widget_get_height(GTK_WIDGET(w)) : 0;
	GdkFrameClock *c = w ? gtk_widget_get_frame_clock(GTK_WIDGET(w)) : NULL;
	int lit = -1, kinds = -1;
	if (re && W && H) {
		g_autoptr(GdkPaintable) pa = gtk_widget_paintable_new(GTK_WIDGET(v));
		GtkSnapshot *sn = gtk_snapshot_new();
		gdk_paintable_snapshot(pa, sn, W, H);
		GskRenderNode *no = gtk_snapshot_free_to_node(sn);
		if (no) {
			g_autoptr(GdkTexture) te = gsk_renderer_render_texture(re, no, NULL);
			int tw = gdk_texture_get_width(te), th = gdk_texture_get_height(te);
			guint32 *px = g_malloc((gsize)tw * th * 4);
			gdk_texture_download(te, (guchar *)px, (gsize)tw * 4);
			g_autoptr(GHashTable) seen = g_hash_table_new(NULL, NULL);
			int l = 0, all = 0;
			for (int i = 0; i < tw * th; i += 13, all++) {
				guint32 q = px[i];
				if ((q & 255) + (q >> 8 & 255) + (q >> 16 & 255) > 30)
					l++;
				if (g_hash_table_size(seen) < 999)
					g_hash_table_add(seen, GUINT_TO_POINTER((q & 0xffffff) + 1));
			}
			lit = all ? l * 100 / all : -1;
			/* only for a trial page of ours */
			if (g_getenv("NOXEN_HTML") && (n == 2 || n == 6)) {
				g_autofree char *f = g_strdup_printf("%s/noxen-page-%d.png", g_get_user_runtime_dir(), n);
				gdk_texture_save_to_png(te, f);
			}
			kinds = g_hash_table_size(seen);
			g_free(px);
			gsk_render_node_unref(no);
		}
	}
	g_printerr("diag %ds %s progress %.2f loading %d first screen %s window %dx%d %s frames %" G_GINT64_FORMAT " page lit %d%% colours %d\n", n * 3, site->id,
	           webkit_web_view_get_estimated_load_progress(v), webkit_web_view_is_loading(v), gtk_widget_get_visible(cover) ? "there" : "gone", W, H, re ? G_OBJECT_TYPE_NAME(re) : "-",
	           c ? gdk_frame_clock_get_frame_counter(c) : (gint64)-1, lit, kinds);
	return n < 12;
}
#endif

/* the page starts after our first screen is up: the app answers the finger at
 * once, WebKit's processes start under it */
static gboolean begin(gpointer d)
{
	(void)d;
	WebKitMemoryPressureSettings *m = webkit_memory_pressure_settings_new();
	/* 2 GB for everything: frees caches from 315 MB, harder from 500 */
	webkit_memory_pressure_settings_set_memory_limit(m, 700);
	webkit_memory_pressure_settings_set_conservative_threshold(m, 0.45);
	webkit_memory_pressure_settings_set_strict_threshold(m, 0.72);
	webkit_memory_pressure_settings_set_poll_interval(m, 20);
	webkit_network_session_set_memory_pressure_settings(m);

	g_autofree char *data = g_build_filename(g_get_user_data_dir(), "noxen-apps", site->id, NULL);
	g_autofree char *cache = g_build_filename(g_get_user_cache_dir(), "noxen-apps", site->id, NULL);
	g_mkdir_with_parents(data, 0700);
	g_mkdir_with_parents(cache, 0700);
	session = webkit_network_session_new(data, cache);
	WebKitCookieManager *c = webkit_network_session_get_cookie_manager(session);
	g_autofree char *cookies = g_build_filename(data, "cookies.sqlite", NULL);
	webkit_cookie_manager_set_persistent_storage(c, cookies, WEBKIT_COOKIE_PERSISTENT_STORAGE_SQLITE);
	webkit_cookie_manager_set_accept_policy(c, WEBKIT_COOKIE_POLICY_ACCEPT_NO_THIRD_PARTY);
	webkit_network_session_set_itp_enabled(session, FALSE);
	g_signal_connect(session, "download-started", G_CALLBACK(on_download), NULL);

	context = g_object_new(WEBKIT_TYPE_WEB_CONTEXT, "memory-pressure-settings", m, NULL);
	webkit_memory_pressure_settings_free(m);
	webkit_web_context_set_cache_model(context, WEBKIT_CACHE_MODEL_WEB_BROWSER);

	content = webkit_user_content_manager_new();
	WebKitUserStyleSheet *css = webkit_user_style_sheet_new(CSS_LIGHT, WEBKIT_USER_CONTENT_INJECT_ALL_FRAMES, WEBKIT_USER_STYLE_LEVEL_USER, NULL, NULL);
	webkit_user_content_manager_add_style_sheet(content, css);
	webkit_user_style_sheet_unref(css);
	WebKitUserScript *js = webkit_user_script_new(JS_VIDEO, WEBKIT_USER_CONTENT_INJECT_ALL_FRAMES, WEBKIT_USER_SCRIPT_INJECT_AT_DOCUMENT_START, NULL, NULL);
	webkit_user_content_manager_add_script(content, js);
	webkit_user_script_unref(js);
	g_autofree char *filters = g_build_filename(g_get_user_cache_dir(), "noxen-apps", "filters", NULL);
	webkit_user_content_filter_store_load(webkit_user_content_filter_store_new(filters), "apps-1", NULL, on_filter_there, NULL);
	/* counts only, no words: elements, loaded pictures, scrolled or not. In a
	   world of its own, the site can neither see nor call it */
	WebKitUserScript *eye = webkit_user_script_new_for_world(JS_SEEN, WEBKIT_USER_CONTENT_INJECT_TOP_FRAME, WEBKIT_USER_SCRIPT_INJECT_AT_DOCUMENT_END, "noxen", NULL, NULL);
	webkit_user_content_manager_add_script(content, eye);
	webkit_user_script_unref(eye);
	g_signal_connect(content, "script-message-received::seen", G_CALLBACK(on_seen), NULL);
	webkit_user_content_manager_register_script_message_handler(content, "seen", "noxen");

	hold_begin();
	WebKitWebView *v = add_view(NULL);
	loading_since = g_get_monotonic_time();
#ifdef NOXEN_DIAG
	{
		/* a trial page, and engine switches: NAME or -NAME */
		g_autofree char *html = NULL;
		if (g_getenv("NOXEN_FEATURES")) {
			g_auto(GStrv) l = g_strsplit(g_getenv("NOXEN_FEATURES"), ",", -1);
			WebKitFeatureList *fl = webkit_settings_get_all_features();
			for (int i = 0; l[i]; i++)
				for (gsize k = 0; k < webkit_feature_list_get_length(fl); k++) {
					WebKitFeature *fe = webkit_feature_list_get(fl, k);
					gboolean off = l[i][0] == '-';
					if (!strcmp(webkit_feature_get_identifier(fe), l[i] + off)) {
						webkit_settings_set_feature_enabled(webkit_web_view_get_settings(v), fe, !off);
						g_printerr("diag switch %s\n", l[i]);
					}
				}
		}
		if (g_getenv("NOXEN_HTML") && g_file_get_contents(g_getenv("NOXEN_HTML"), &html, NULL, NULL)) {
			webkit_web_view_load_html(v, html, "https://example.invalid/");
			g_signal_connect(v, "notify::title", G_CALLBACK(diag_title), NULL);
		} else
			webkit_web_view_load_uri(v, site->url);
	}
#else
	webkit_web_view_load_uri(v, site->url);
#endif
	g_timeout_add(2000, keep_tick, v);
	g_timeout_add(9000, long_enough, v);
#ifdef NOXEN_DIAG
	g_timeout_add(3000, diag_tick, v);
#endif
#ifdef NOXEN_TEST
	test_begin(v);
#endif
	/* from here on a page over another slides in from the side */
	gtk_stack_set_transition_type(GTK_STACK(stack), GTK_STACK_TRANSITION_TYPE_SLIDE_LEFT_RIGHT);
	gtk_stack_set_transition_duration(GTK_STACK(stack), 260);
	return G_SOURCE_REMOVE;
}

static void on_map(GtkWidget *w, gpointer d)
{
	(void)w, (void)d;
	/* two frames: the first screen is on the glass */
	g_timeout_add(40, begin, NULL);
}

static void activate(GtkApplication *app, gpointer d)
{
	(void)d;
	if (window) {
		gtk_window_present(GTK_WINDOW(window));
		return;
	}
	g_object_set(gtk_settings_get_default(), "gtk-application-prefer-dark-theme", TRUE, NULL);
	window = gtk_application_window_new(app);
	gtk_window_set_title(GTK_WINDOW(window), site->name);
	gtk_window_set_decorated(GTK_WINDOW(window), FALSE);
	gtk_window_set_default_size(GTK_WINDOW(window), 600, 900);
	GtkWidget *over = gtk_overlay_new();
	stack = gtk_stack_new();
	/* the page reaches the shell as its own picture: GTK does not draw it a
	 * second time (27 -> 40 frames a second in the browser). NOXEN_OFFLOAD=0
	 * goes back */
	const char *off = g_getenv("NOXEN_OFFLOAD");
	gtk_overlay_set_child(GTK_OVERLAY(over), off && !strcmp(off, "0") ? stack : gtk_graphics_offload_new(stack));
	cover = make_cover();
	gtk_overlay_add_overlay(GTK_OVERLAY(over), cover);
	gtk_window_set_child(GTK_WINDOW(window), over);
	GtkEventController *k = gtk_event_controller_key_new();
	gtk_event_controller_set_propagation_phase(k, GTK_PHASE_CAPTURE);
	g_signal_connect(k, "key-pressed", G_CALLBACK(on_key), NULL);
	gtk_widget_add_controller(window, k);
	GtkEventController *any = gtk_event_controller_legacy_new();
	gtk_event_controller_set_propagation_phase(any, GTK_PHASE_CAPTURE);
	g_signal_connect(any, "event", G_CALLBACK(on_any), NULL);
	gtk_widget_add_controller(window, any);
	cover_says(NULL);
	if (last_pic)
		gtk_widget_set_visible(cover_spin, FALSE);
#ifdef NOXEN_DIAG
	g_printerr("diag first screen: %s\n", last_pic ? "the last page" : "the sign");
#endif
	g_signal_connect(window, "map", G_CALLBACK(on_map), NULL);
	gtk_window_present(GTK_WINDOW(window));
}

static gboolean on_term(gpointer app)
{
	keep_screen(FALSE);
	g_application_quit(G_APPLICATION(app));
	return G_SOURCE_CONTINUE;
}

int main(int argc, char **argv)
{
	for (size_t i = 0; argc > 1 && i < G_N_ELEMENTS(SITES); i++)
		if (!strcmp(argv[1], SITES[i].id))
			site = &SITES[i];
	if (argc > 1 && !strcmp(argv[1], "--list")) {
		for (size_t i = 0; i < G_N_ELEMENTS(SITES); i++)
			g_print("%s\t%s\t%s\t%s\n", SITES[i].id, SITES[i].name, SITES[i].a, SITES[i].b);
		return 0;
	}
	/* any website put on the home as an app of its own:
	 * noxen-app --site s1f3a ADDRESS NAME (the name as n:Two%20words) */
	if (argc == 5 && !strcmp(argv[1], "--site") && g_str_has_prefix(argv[3], "http") && g_str_has_prefix(argv[4], "n:")
	    && argv[2][0] == 's' && argv[2][1] && strspn(argv[2] + 1, "0123456789abcdef") == strlen(argv[2] + 1)) {
		static Site own;
		g_autoptr(GUri) u = g_uri_parse(argv[3], G_URI_FLAGS_PARSE_RELAXED, NULL);
		const char *h = u ? g_uri_get_host(u) : NULL;
		char *n = g_uri_unescape_string(argv[4] + 2, NULL);
		if (h && *h) {
			for (size_t i = 0; i < 2; i++)
				if (g_str_has_prefix(h, i ? "m." : "www.") && strchr(h + (i ? 2 : 4), '.'))
					h += i ? 2 : 4;
			own = (Site){ g_strdup(argv[2]), n && *n && g_utf8_validate(n, -1, NULL) ? n : g_strdup(h), g_strdup(argv[3]),
				g_strdup_printf("%s accounts.google.com appleid.apple.com", h), FALSE, "#7d8596", "#3a4150" };
			site = &own;
		}
	}
	if (!site) {
		g_printerr("noxen-app: which one? noxen-app --list\n");
		return 2;
	}
	last_reader = g_thread_new("last", read_last, NULL);
#ifdef NOXEN_DIAG
	{
		/* trials without a new build: NAME=value lines */
		g_autofree char *f = g_build_filename(g_get_user_runtime_dir(), "noxen-env", NULL), *s = NULL;
		if (g_file_get_contents(f, &s, NULL, NULL)) {
			g_auto(GStrv) l = g_strsplit(s, "\n", -1);
			for (int i = 0; l[i]; i++) {
				char *e = strchr(l[i], '=');
				if (e) {
					*e = 0;
					g_setenv(l[i], e + 1, TRUE);
				}
			}
		}
	}
#endif
	gpu = !g_strcmp0(g_getenv("NOXEN_WL_GPU"), "1") && g_file_test("/dev/dri/renderD128", G_FILE_TEST_EXISTS);
	/* before the first call into GTK or WebKit; the web processes inherit them */
	g_setenv("GTK_A11Y", "none", FALSE);
	g_setenv("GTK_IM_MODULE", "wayland", FALSE);
	g_setenv("GST_REGISTRY_FORK", "no", FALSE);
	/* a short list of fonts: the system's rules made each search go through
	 * 273 names, a third of the time TikTok took to open (26/12) */
	if (g_file_test("/usr/share/fontconfig/noxen-web.conf", G_FILE_TEST_EXISTS))
		g_setenv("FONTCONFIG_FILE", "/usr/share/fontconfig/noxen-web.conf", FALSE);
	if (gpu) {
		g_setenv("GDK_DISABLE", "vulkan", TRUE);
		/* the page painted by the GPU as well: on the tablet Reddit scrolled at
		 * 27 frames a second instead of 16, Pinterest's page kept half a
		 * core free (25/12, with the apps' own graphics driver) */
		g_setenv("WEBKIT_SKIA_ENABLE_CPU_RENDERING", "0", FALSE);
		/* plain pictures can go on the screen by themselves, past the
		 * shell; compressed ones cannot (39 -> 59 frames a second) */
		if (g_strcmp0(g_getenv("NOXEN_OFFLOAD"), "0"))
			g_setenv("WEBKIT_DMABUF_RENDERER_BUFFER_FORMAT", "XR24:0", FALSE);
	} else {
		g_setenv("GSK_RENDERER", "cairo", FALSE);
		g_setenv("GDK_DISABLE", "gl,vulkan", FALSE);
	}
	g_set_prgname(site->id);
	g_autofree char *id = g_strdup_printf("app.noxen.%s", site->id);
	/* the interface keeps one of each: no bus needed for it */
	g_autoptr(GtkApplication) app = gtk_application_new(id, G_APPLICATION_NON_UNIQUE);
	g_signal_connect(app, "activate", G_CALLBACK(activate), NULL);
	g_unix_signal_add(SIGTERM, on_term, app);
	int r = g_application_run(G_APPLICATION(app), 1, argv);
	keep_screen(FALSE);
	return r;
}
