"""The pages of NOXEN Recovery, for the page language of TWRP (theme version 3).

The design is 1080 x 1920 points. Every page is made of the same few parts, so
nothing is placed by hand twice. Words live in `words.py`, in English and
Arabic; the recovery cannot join Arabic letters, so they come joined and in
the order they are drawn.
"""
from xml.sax.saxutils import escape as esc

W, H = 1080, 1920
INK, SOFT, HAIR, BAD, GOOD = "#ECEEF4", "#8A90A2", "#FFFFFF1C", "#FF6A60", "#8FE3B0"
BG = "#08090D"


def cond(c):
    """('a', 'b'), ('a', '!=', 'b'), 'file:/x' or '!file:/x'"""
    out = ""
    for x in c or ():
        if isinstance(x, str):
            no = x.startswith("!")
            out += '<condition var1="fileexists"%s var2="%s"/>' % (' op="!="' if no else "", x.split("file:")[1])
        elif len(x) == 2:
            out += '<condition var1="%s" var2="%s"/>' % x
        else:
            out += '<condition var1="%s" op="%s" var2="%s"/>' % (x[0], esc(x[1]), x[2])
    return out


def act(*a):
    return "".join('<action function="%s">%s</action>' % (f, esc(v)) for f, v in a)


def do(a, c=None):
    return "<action>%s%s</action>" % (cond(c), act(*a))


def key(k, *a):
    return '<action><touch key="%s"/>%s</action>' % (k, act(*a))


def text(t, x, y, font="nx_body", color=INK, c=None, place=5):
    return '<text>%s<font resource="%s" color="%s"/><placement x="%d" y="%d" placement="%d"/><text>%s</text></text>' % (cond(c), font, color, x, y, place, esc(t))


def image(n, x, y, c=None, place=4):
    return '<image>%s<image resource="%s"/><placement x="%d" y="%d" placement="%d"/></image>' % (cond(c), n, x, y, place)


def button(x, y, w, h, back, a, c=None):
    return '<button>%s<highlight color="#FFFFFF1E"/><image resource="%s"/><placement x="%d" y="%d" w="%d" h="%d"/>%s</button>' % (cond(c), back, x, y, w, h, act(*a))


def pill(y, label, a, kind="nx_pill", color=INK, c=None):
    """A wide button with its word in the middle"""
    return button(72, y, 936, 132, kind, a, c) + text(label, 540, y + 38, "nx_strong", color, c)


EN, AR = [("tw_language", "!=", "ar")], [("tw_language", "ar")]


def side(t, x, y, font="nx_body", color=INK, c=None):
    """From the side the language is read from, x away from the edge"""
    return text(t, x, y, font, color, (c or []) + EN, 0) + text(t, W - x, y, font, color, (c or []) + AR, 1)


def hair(y, x=72, w=936):
    return '<fill color="%s"><placement x="%d" y="%d" w="%d" h="2"/></fill>' % (HAIR, x, y, w)


def moving(n, x, y, fps=20, once=False):
    """Frames nx_n001 and on; once: it stays at the last one (no <loop>)"""
    return '<animation><placement x="%d" y="%d"/><resource name="nx_%s"/><speed fps="%d" render="1"/>%s</animation>' % (x, y, n, fps, "" if once else '<loop frame="1"/>')


def row(i, icon, name, hint, a, y0=330, c=None, h=140):
    """A line of a list: icon, name, what it is"""
    y = y0 + i * h
    b = '<button>%s<fill color="#08090D"/><highlight color="#FFFFFF14"/><placement x="0" y="%d" w="1080" h="%d"/>%s</button>' % (cond(c), y, h, act(*a))
    b += side(name, 176, y + h // 2 - 48, "nx_strong", INK, c) + side(hint, 176, y + h // 2 + 8, "nx_small", SOFT, c)
    for l, x, ax, ar in ((EN, 102, 992, "nx_go"), (AR, 978, 88, "nx_og")):
        b += image(icon, x, y + h // 2, (c or []) + l) + image(ar, ax, y + h // 2, (c or []) + l)
    return b + hair(y + h - 2, 176 if i >= 0 else 72, 832)


def status():
    """The top line: the time and the battery"""
    return text("%tw_time%", 72, 34, "nx_num", SOFT, None, 0) + text("%tw_battery%", W - 72, 34, "nx_num", SOFT, None, 1)


def base(title, sub="", back="nx_home", home="nx_load"):
    t = '<background color="%s"/>' % BG + status()
    t += side(title, 72, 118, "nx_title")
    if sub:
        t += side(sub, 72, 220, "nx_small", SOFT)
    t += moving("rule", 72, 290, 30, True)
    return t + key("back", ("page", back)) + key("home", ("page", home))


TABS = [("nx_home", "{@nx_t_home}"), ("nx_snaps", "{@nx_t_keep}"), ("nx_care", "{@nx_t_care}"), ("nx_tools", "{@nx_t_tool}")]


def tabs(on):
    """Words only. The one that is open has the light over it"""
    o = hair(1772, 0, 1080)
    for l, order in ((EN, TABS), (AR, TABS[::-1])):
        for i, (p, t) in enumerate(order):
            x = 135 + i * 270
            o += '<button>%s<fill color="#08090D"/><highlight color="#FFFFFF14"/><placement x="%d" y="1774" w="270" h="146"/>%s</button>' % (cond(l), x - 135, act(("page", p)))
            if p == on:
                o += '<fill color="%s">%s<placement x="%d" y="1770" w="110" h="5"/></fill>' % (INK, cond(l), x - 55)
            o += text(t, x, 1822, "nx_tab", INK if p == on else SOFT, l)
    return o


KEYS = key("power", ("togglebacklight", "")) + key("power+voldown", ("screenshotinternal", "")) + '<action><touch hkey="power"/>%s</action>' % act(("page", "nx_power"))


def page(name, body):
    return '<page name="%s">%s%s</page>\n' % (name, body, KEYS)


def go(p):
    return [("page", p)]


def ask(what, title, one, two="{@nx_none}", danger=False, back="nx_home"):
    """Every change is asked for on a page of its own first"""
    return [("set", "nx_do=" + what), ("set", "nx_t={@%s}" % title), ("set", "nx_1={@%s}" % one), ("set", "nx_2=" + (two if two.startswith("{") else "{@%s}" % two)),
            ("set", "nx_danger=%d" % danger), ("set", "nx_back=" + back), ("page", "nx_ask")]


def look(what, title, back):
    """What only looks is not asked for"""
    return [("set", "nx_do=" + what), ("set", "nx_t={@%s}" % title), ("set", "nx_back=" + back), ("page", "nx_run")]


HOME = "/tmp/nx/"
START = [("set", "tw_action_param=system"), ("page", "nx_restart")]


def off(what):
    return [("set", "tw_action_param=" + what), ("page", "nx_restart")]


def pages():
    o = ""
    # Reads the system once and then loads the pages again, with its values in
    # them. The file live.ok says that they are read: no way to go round
    here, not_yet = ["file:" + HOME + "live.ok"], ["!file:" + HOME + "live.ok"]
    face = '<background color="%s"/>' % BG + image("nx_logo", 540, 700) + moving("light", 0, 980, 14) + text("{@nx_look}", 540, 1360, "nx_small", SOFT)
    o += page("nx_load", face
              + do([("page", "nx_gate")], here)
              + do([("set", "tw_operation_state=0"), ("cmd", "/sbin/nx status")], not_yet)
              + do([("set", "of_reload_back=nx_gate"), ("reload", "")], [("tw_operation_state", "1"), "file:" + HOME + "live.ok"]))
    # the system's language, once; then what the system asked for, or the first page
    turn, todo = ["file:" + HOME + "is.arabic", "!file:" + HOME + "lang.ok", ("tw_language", "!=", "ar")], "file:" + HOME + "is.todo"
    handed, alone = "file:" + HOME + "handed", "!file:" + HOME + "handed"  # our interface sent for one page
    locked = ["file:" + HOME + "is.locked", ("nx_open", "!=", "1"), alone]
    o += page("nx_gate", '<background color="%s"/>' % BG + do([("adb", "disable"), ("page", "nx_pin")], locked) + do(go("nx_open"), ["!file:" + HOME + "is.locked"]) + do(go("nx_open"), [("nx_open", "1")]) + do(go("nx_open"), ["file:" + HOME + "is.locked", ("nx_open", "!=", "1"), handed]))
    # the computer may come in once the lock is open; the clock is the system's
    o += page("nx_open", '<background color="%s"/>' % BG + do([("startmtp", ""), ("adb", "enable"), ("set", "adb_started=1")], [("adb_started", "!=", "1")])
              + do([("set", "tw_time_zone_guisel=%nx_v_tz%"), ("set", "tw_time_zone_guioffset=0"), ("set", "tw_time_zone_guidst=1"), ("setguitimezone", "")], [("nx_v_tz", "!=", "-")]) + do(go("nx_first")))
    o += page("nx_first", face
              + do([("cmd", "touch /tmp/nx/lang.ok"), ("set", "tw_language=ar"), ("set", "of_reload_back=nx_first"), ("setlanguage", ""), ("reload", "")], turn)
              + "".join(do(go(p), t + w) for p, t in (("nx_auto", [alone, todo]), ("nx_home", [alone, "!" + todo]), ("nx_term", [handed, "file:" + HOME + "to.term"]), ("nx_usb", [handed, "file:" + HOME + "to.usb"])) for w in (["!file:" + HOME + "is.arabic"], [("tw_language", "ar")], ["file:" + HOME + "lang.ok", ("tw_language", "!=", "ar")])))

    b = '<background color="%s"/>' % BG + status()
    ok, loop, none = ["file:" + HOME + "is.system"], ["file:" + HOME + "is.loop"], ["file:" + HOME + "is.nosystem"]
    for c, e, a, z, col in [(ok, "ice", "{@nx_s_ok}", "{@nx_s_ok2}", INK), (loop, "amber", "{@nx_s_loop}", "{@nx_s_loop2}", "#FFC98A"), (none, "ember", "{@nx_s_none}", "{@nx_s_none2}", "#FFA49C")]:
        b += '<image>%s<image resource="nx_edge_%s"/><placement x="0" y="330"/></image>' % (cond(c), e)
        b += side(a, 72, 262, "nx_huge", col, c) + side(z, 76, 408, "nx_body", SOFT, c)
    # a button, not an <action>: one with a condition also runs without a touch
    for l, x, px, lx in ((EN, 110, 1004, 880), (AR, 970, 76, 200)):
        for at, a in ((px, [("page", "nx_power")]), (lx, [("set", "tw_language={@nx_other}"), ("page", "nx_lang")])):
            b += '<button>%s<fill color="%s"/><highlight color="#FFFFFF14"/><placement x="%d" y="96" w="116" h="108"/>%s</button>' % (cond(l), BG, at - 58, act(*a))
        b += image("nx_mark", x, 150, l) + image("nx_i_power", px, 150, l) + text("{@nx_other_name}", lx, 124, "nx_both", INK, l)
    b += button(72, 668, 936, 132, "nx_main", START) + text("{@nx_start}", 540, 706, "nx_strong", "#0B0D14")
    b += text("%nx_v_ver%   /   %tw_battery%   /   %nx_v_free%", 540, 828, "nx_num", SOFT)
    y = 896
    b += hair(y, 72, 936)
    for i, (ic, n, z, a) in enumerate([
        ("magic", "{@nx_fix}", "{@nx_fix2}", ask("fix", "nx_fix", "nx_fix_a", "nx_fix_b")),
        ("back", "{@nx_goback}", "{@nx_goback2}", go("nx_goback")),
        ("safe", "{@nx_safe}", "{@nx_safe2}", ask("safe", "nx_safe", "nx_safe_a", "nx_safe_b")),
        ("health", "{@nx_health}", "{@nx_health3}", look("health", "nx_health", "nx_home")),
        ("snap", "{@nx_n_new}", "{@nx_n_new2}", ask("snapshot", "nx_n_new", "nx_n_new_a", "nx_n_new_b")),
        ("install", "{@nx_inst}", "{@nx_inst2}", go("nx_install")),
    ]):
        b += row(i, "nx_i_" + ic, n, z, a, y, h=134)
    # whose it is, when the owner wrote that in the system
    b += text("{@nx_found} %nx_v_owner%", 540, 1720, "nx_tiny", SOFT, ["file:" + HOME + "is.owner"] + EN) + text("%nx_v_owner% {@nx_found}", 540, 1720, "nx_tiny", SOFT, ["file:" + HOME + "is.owner"] + AR)
    o += page("nx_home", b + tabs("nx_home") + key("home", ("page", "nx_again")))
    o += page("nx_again", '<background color="%s"/>' % BG + do([("cmd", "rm -f /tmp/nx/live.ok"), ("page", "nx_load")]))
    o += page("nx_lang", '<background color="%s"/>' % BG + do([("cmd", "touch /tmp/nx/lang.ok"), ("set", "of_reload_back=nx_home"), ("setlanguage", ""), ("reload", "")]))

    def listed(name, title, sub, back, rows, tab=None):
        b = base(title, sub, back)
        for i, w in enumerate(rows):
            b += w(i) if callable(w) else row(i, "nx_i_" + w[0], w[1], w[2], w[3])
        return page(name, b + (tabs(tab) if tab else ""))

    q = lambda what, k, danger=False, back="nx_home": ask(what, k, k + "_a", k + "_b", danger, back)
    o += listed("nx_power", "{@nx_power}", "", "nx_home", [
        ("safe", "{@nx_start}", "{@nx_p_start2}", START), ("reset", "{@nx_p_rec}", "{@nx_p_rec2}", off("recovery")),
        ("usb", "{@nx_p_down}", "{@nx_p_down2}", off("download")), ("power", "{@nx_off}", "{@nx_off2}", off("poweroff"))])

    has, hasnt = ["file:" + HOME + "is.snapshot"], ["!file:" + HOME + "is.snapshot"]
    newest = lambda back: lambda i: row(i, "nx_i_back", "{@nx_b_new}", "%nx_v_snap%", ask("bring newest", "nx_b_new", "nx_b_a", "nx_b_b", True, back), c=has) + row(i, "nx_i_snap", "{@nx_b_no}", "{@nx_b_no2}", go("nx_snaps"), c=hasnt)
    o += listed("nx_goback", "{@nx_goback}", "{@nx_goback_s}", "nx_home", [
        ("screen", "{@nx_b_ui}", "{@nx_b_ui2}", q("old-interface", "nx_b_ui", back="nx_goback")), newest("nx_goback"),
        ("chip", "{@nx_k_back}", "{@nx_k_back2}", q("boot-kept", "nx_k_back", True, "nx_goback")),
        ("chip", "{@nx_b_boot}", "{@nx_b_boot2}", q("boot", "nx_b_boot", True, "nx_goback"))])
    o += listed("nx_snaps", "{@nx_snap}", "{@nx_snap_s}", "nx_home", [
        ("snap", "{@nx_n_new}", "{@nx_n_new2}", q("snapshot", "nx_n_new", back="nx_snaps")), newest("nx_snaps"),
        ("back", "{@nx_b_old}", "{@nx_b_old2}", ask("bring before", "nx_b_old", "nx_b_a", "nx_b_b", True, "nx_snaps")),
        ("chip", "{@nx_k_keep}", "{@nx_k_keep2}", q("boot-keep", "nx_k_keep", back="nx_snaps")),
        ("card", "{@nx_c_to}", "{@nx_c_to2}", q("to-card", "nx_c_to", back="nx_snaps")),
        ("install", "{@nx_c_from}", "{@nx_c_from2}", q("from-card", "nx_c_from", back="nx_snaps")),
        ("files", "{@nx_c_files}", "{@nx_c_files2}", q("files-to-card", "nx_c_files", back="nx_snaps")),
        ("space", "{@nx_diff}", "{@nx_diff2}", look("changed", "nx_diff", "nx_snaps")),
        ("erase", "{@nx_n_drop}", "{@nx_n_drop2}", q("drop", "nx_n_drop", True, "nx_snaps"))], "nx_snaps")
    o += listed("nx_care", "{@nx_care}", "{@nx_care_s}", "nx_home", [
        ("health", "{@nx_health}", "{@nx_health3}", look("health", "nx_health", "nx_care")),
        ("repair", "{@nx_repair}", "{@nx_repair2}", q("repair", "nx_repair", back="nx_care")),
        ("space", "{@nx_space}", "{@nx_space2}", q("space", "nx_space", back="nx_care")),
        ("report", "{@nx_msgs}", "{@nx_msgs2}", go("nx_logs")),
        ("files", "{@nx_report}", "{@nx_report2}", q("report", "nx_report", back="nx_care")),
        ("chip", "{@nx_ram}", "{@nx_ram2}", look("memory", "nx_ram", "nx_care")),
        ("screen", "{@nx_x_col}", "{@nx_x_col2}", go("nx_c1")),
        ("touch", "{@nx_x_tap}", "{@nx_x_tap2}", go("nx_touch")),
        ("reset", "{@nx_reset}", "{@nx_reset2}", go("nx_resets"))], "nx_care")
    o += listed("nx_logs", "{@nx_msgs}", "{@nx_msgs2}", "nx_care", [
        (ic, "{@%s}" % t, "{@%s2}" % t, look("messages " + w, t, "nx_logs")) for ic, w, t in
        (("screen", "shell", "nx_l_ui"), ("chip", "kernel", "nx_l_ker"), ("safe", "guard", "nx_l_boot"), ("install", "changes", "nx_l_new"))])

    # spots and dead points show on one plain colour
    col = ["#FF0000", "#00FF00", "#0000FF", "#FFFFFF", "#000000", "#808080"]
    for i, c in enumerate(col):
        to = go("nx_c%d" % (i + 2)) if i + 1 < len(col) else go("nx_care")
        o += page("nx_c%d" % (i + 1), '<background color="%s"/>' % c + (text("{@nx_x_hint}", 540, 900, "nx_body", "#FFFFFF") if i == 0 else "")
                  + '<action><touch x="0" y="0" w="1080" h="1920"/>%s</action>' % act(*to) + key("back", ("page", "nx_care")))
    # every square that feels a finger lights up
    b = '<background color="%s"/>' % BG
    n = 0
    for y in range(10):
        for x in range(6):
            n += 1
            at = '<placement x="%d" y="%d" w="176" h="176"/>' % (x * 180 + 2, y * 180 + 2)
            b += '<fill color="#15171F">%s</fill><fill color="%s">%s%s</fill>' % (at, INK, cond([("nx_k%d" % n, "1")]), at)
            b += '<action><touch x="%d" y="%d" w="180" h="180"/>%s</action>' % (x * 180, y * 180, act(("set", "nx_k%d=1" % n)))
    b += '<action><touch x="0" y="1800" w="1080" h="120"/>%s</action>' % act(("page", "nx_untap")) + text("{@nx_x_end}", 540, 1836, "nx_body", SOFT)
    o += page("nx_touch", b + key("back", ("page", "nx_untap")))
    o += page("nx_untap", do([("set", "nx_k%d=0" % i) for i in range(1, 61)] + [("page", "nx_care")]))

    o += listed("nx_resets", "{@nx_reset}", "{@nx_reset_s}", "nx_care", [
        ("screen", "{@nx_r_look}", "{@nx_r_look2}", q("reset-look", "nx_r_look", back="nx_resets")),
        ("wifi", "{@nx_r_wifi}", "{@nx_r_wifi2}", q("forget-wifi", "nx_r_wifi", back="nx_resets")),
        ("erase", "{@nx_r_all}", "{@nx_r_all2}", q("erase", "nx_r_all", True, "nx_resets"))])
    o += listed("nx_install", "{@nx_inst}", "{@nx_inst_s}", "nx_home", [
        ("files", "{@nx_i_file}", "{@nx_i_file2}", go("nx_files")), ("usb", "{@nx_i_pc}", "{@nx_i_pc2}", go("nx_side")),
        ("snap", "{@nx_n_new}", "{@nx_i_first}", q("snapshot", "nx_n_new", back="nx_install"))])
    guard, free = ["!file:" + HOME + "is.unguarded"], ["file:" + HOME + "is.unguarded"]
    o += listed("nx_tools", "{@nx_more}", "{@nx_more2}", "nx_home", [
        ("files", "{@nx_m_files}", "{@nx_m_files2}", go("nx_files")),
        ("usb", "{@nx_m_usb}", "{@nx_m_usb2}", [("adb", "enable"), ("set", "adb_started=1"), ("startmtp", ""), ("page", "nx_usb")]),
        ("snap", "{@nx_m_parts}", "{@nx_m_parts2}", go("nx_parts")),
        ("report", "{@nx_m_term}", "{@nx_m_term2}", go("nx_term")),
        ("lamp", "{@nx_lamp}", "{@nx_lamp2}", [("flashlight", "")]),
        ("key", "{@nx_lock}", "{@nx_lock2}", go("nx_pins")),
        lambda i: row(i, "nx_i_safe", "{@nx_g_on}", "{@nx_g_on2}", q("guard-off", "nx_g_off", True, "nx_tools"), c=guard) + row(i, "nx_i_safe", "{@nx_g_no}", "{@nx_g_no2}", look("guard-on", "nx_g_no", "nx_tools"), c=free),
        ("more", "{@nx_m_adv}", "{@nx_m_adv2}", go("nx_adv")),
        ("info", "{@nx_about}", "{@nx_about2}", go("nx_about"))], "nx_tools")

    o += listed("nx_adv", "{@nx_m_adv}", "{@nx_m_adv2}", "nx_tools", [
        ("space", "{@nx_a_mnt}", "{@nx_a_mnt2}", go("nx_mount")),
        ("usb", "{@nx_i_pc}", "{@nx_i_pc2}", go("nx_side")),
        ("more", "{@nx_a_set}", "{@nx_a_set2}", go("nx_set")),
        ("report", "{@nx_a_log}", "{@nx_a_log2}", look("messages recovery", "nx_a_log", "nx_adv"))])
    b = base("{@nx_m_usb}", "", "nx_leave", "nx_leave") + side("{@nx_u1}", 72, 380, "nx_strong") + side("{@nx_u2}", 72, 470, "nx_body", SOFT) + side("{@nx_u3}", 72, 530, "nx_body", SOFT)
    o += page("nx_usb", b + moving("light", 0, 900, 14) + pill(1500, "{@nx_u_end}", [("stopmtp", ""), ("page", "nx_leave")]))
    o += page("nx_leave", '<background color="%s"/>' % BG + do([("cmd", "/sbin/nx own")], [handed]) + do(go("nx_tools"), [alone]))

    b = base("{@nx_about}", "", "nx_tools") + image("nx_logo", 540, 560)
    for i, t in enumerate(["NOXEN Recovery", "Samsung Galaxy Tab A 10.1  SM-T585", "NOXEN OS %nx_v_ver%", "Kernel %nx_v_kernel%", "github.com/eyad-ayman/noxen-os"]):
        b += text(t, 540, 800 + i * 76, "nx_latin", INK if i == 0 else SOFT)
    o += page("nx_about", b + pill(1560, "{@nx_lic}", go("nx_licence")))
    # the notices of everyone whose code is here stay whole in licences.txt (GPLv3)
    b = base("{@nx_lic}", "", "nx_about")
    for i, t in enumerate(["NOXEN Recovery is free software under the", "GNU General Public License, version 3.", "It comes with no warranty.", "", "Based on TWRP, by the", "TeamWin Recovery Project", "", "Every notice and source:", "/twres/licences.txt", "gnu.org/licenses/gpl-3.0"]):
        b += text(t, 72, 380 + i * 66, "nx_latin2", INK if i in (4, 5) else SOFT, None, 0)
    o += page("nx_licence", b)

    b = base("%nx_t%", "", "%nx_back%") + side("%nx_1%", 72, 370, "nx_body", "#C3C7D3") + side("%nx_2%", 72, 436, "nx_body", "#C3C7D3")
    calm, grave = [("nx_danger", "0")], [("nx_danger", "1")]
    for c, e in ((calm, "ice"), (grave, "ember")):
        b += '<image>%s<image resource="nx_edge_%s"/><placement x="0" y="800"/></image>' % (cond(c), e)
    b += pill(1330, "{@nx_do_it}", go("nx_run"), "nx_main", "#0B0D14", calm) + pill(1330, "{@nx_do_it}", go("nx_run"), "nx_red", "#FFFFFF", grave)
    o += page("nx_ask", b + pill(1490, "{@nx_no}", [("page", "%nx_back%")]))

    term = '<fill color="#0F1118"><placement x="40" y="690" w="1000" h="730"/></fill>' + hair(690, 40, 1000) + '<console><placement x="72" y="720" w="940" h="670"/><font resource="nx_log" spacing="14"/><color foreground="#D9DCE6" background="#0F1118" scroll="#4A4F5E"/></console>'
    head = '<background color="%s"/>' % BG + status() + side("%nx_t%", 72, 118, "nx_title") + term
    busy = head + side("{@nx_busy}", 72, 220, "nx_small", SOFT) + moving("light", 0, 330, 14)
    # no way out of it while it works: no keys here
    work = lambda c, to: do([("set", "tw_operation_state=0"), ("set", "tw_terminal_location=/"), ("terminalcommand", c)]) + do(go(to), [("tw_operation_state", "1")])
    o += page("nx_run", busy + work("NX_LANG=%tw_language% /sbin/nx %nx_do%", "nx_done"))
    # asked for by the system: done, and back to it when all went well
    o += page("nx_auto", do([("set", "nx_t={@nx_auto}"), ("set", "nx_back=nx_home")]) + busy + work("NX_LANG=%tw_language% /sbin/nx todo", "nx_autodone"))
    ok, no = [("tw_operation_status", "0")], [("tw_operation_status", "!=", "0")]
    o += page("nx_autodone", '<background color="%s"/>' % BG + do(START, ok) + do(go("nx_done"), no))
    b = head
    for n, c, t, k in (("tick", ok, "{@nx_good}", GOOD), ("cross", no, "{@nx_bad}", BAD)):
        for l, x in ((EN, 72), (AR, 858)):
            b += moving(n, x, 390, 30, True).replace("<animation>", "<animation>" + cond(c + l))
        b += side(t, 72, 590, "nx_strong", k, c)
    b += pill(1450, "{@nx_start}", START, "nx_main", "#0B0D14", ok) + pill(1450, "{@nx_fix}", ask("fix", "nx_fix", "nx_fix_a", "nx_fix_b"), "nx_main", "#0B0D14", no)
    b += pill(1610, "{@nx_again}", [("page", "%nx_back%")])
    o += page("nx_done", b + key("back", ("page", "%nx_back%")) + key("home", ("page", "nx_load")))
    return o


PLACE = '<placement x="%d" y="%d" w="%d" h="%d"/>'
LOOK = '<highlight color="#FFFFFF14"/><background color="%s"/><fastscroll linecolor="#00000000" rectcolor="#5A6072" w="40" linew="0" rectw="6" recth="90"/><font resource="nx_list" spacing="44" color="%s"/>' % (BG, INK)
TICKS = '<icon selected="nx_i_on" unselected="nx_i_off"/><iconsize w="100" h="60" padding="20"/>'


def parts_list(kind, data, y, h):
    return '<partitionlist>%s%s%s%s<listtype name="%s"/></partitionlist>' % (PLACE % (40, y, 1000, h), LOOK, TICKS, data, kind)


def folder_list(y, h, path, data, name, extra=""):
    return ('<fileselector>%s%s<icon folder="nx_i_files" file="nx_i_report"/><iconsize w="100" h="60" padding="20"/><sort name="tw_gui_sort_order"/>'
            '<filter folders="1" files="1"%s/><path name="%s"%s/><data name="%s"/><selection name="%s"/></fileselector>') % (PLACE % (40, y, 1000, h), LOOK, extra, path, ' default="/sdcard"' if not extra else "", data, name)


def window(y, h):
    """The message window as wide as an installer's drawing: 50 signs and more"""
    return '<fill color="#0F1118">%s</fill>' % (PLACE % (20, y, 1040, h)) + '<console>%s<font resource="nx_mono" spacing="4"/><color foreground="#C3C7D3" background="#0F1118" scroll="#5A6072"/></console>' % (PLACE % (52, y + 24, 976, h - 48))


def keys(x, y, rows, font="nx_both", h=160, w=108):
    return ('<keyboard><placement x="%d" y="%d" w="1080" h="%d"/><background color="#0F1118"/><key-alphanumeric color="#0F1118" font="%s" textcolor="%s"/><key-other color="#171A24" font="%s" textcolor="%s"/>'
            '<longpress font="nx_tiny" textcolor="%s" x="12" y="8"/><highlight color="#FFFFFF22"/><capshighlight color="#FFFFFF22"/><ctrlhighlight color="#FFFFFF44"/>%s</keyboard>') % (x, y, h * 4 if h > 100 else h, font, INK, font, SOFT, SOFT, rows)


def letters():
    """The keyboard of the terminal: letters, capitals, two pages of signs"""
    q = lambda c: esc(c, {'"': "&quot;"})
    lab = '<keylabel key="0:c:8" text="\u232b"/><keylabel key="0:action" text="\u21b5"/><keylabel key=" " text="" noalt="1"/>'

    def rows(n, a, b, c, left, foot, hold, names, cap=""):
        o = '<layout%d><keysize height="160" width="108"%s/>' % (n, cap)
        o += "<row1 %s/>" % " ".join('key%02d="%s"%s' % (i + 1, q(k), ' long%02d="%s"' % (i + 1, q(hold[0][i])) if hold else "") for i, k in enumerate(a))
        o += '<row2 key01="54:" %s key%02d="54:"/>' % (" ".join('key%02d="%s"%s' % (i + 2, q(k), ' long%02d="%s"' % (i + 2, q(hold[1][i])) if hold else "") for i, k in enumerate(b)), len(b) + 2)
        o += '<row3 key01="162:layout%d" %s key09="162:c:8"/>' % (left, " ".join('key%02d="%s"%s' % (i + 2, q(k), ' long%02d="%s"' % (i + 2, q(hold[2][i])) if hold else "") for i, k in enumerate(c)))
        o += '<row4 key01="162:layout%d" key02="/" key03="540: " key04="." key05="162:action"/>' % foot
        return o + "".join('<keylabel key="0:layout%d" text="%s"/>' % x for x in names) + "</layout%d>" % n

    hold = ("1234567890", "@#$%&*-+_", "!\"':;,?")
    a, b, c = "qwertyuiop", "asdfghjkl", "zxcvbnm"
    return lab + rows(1, a, b, c, 2, 3, hold, [(2, "\u21e7"), (3, "?123")]) + rows(2, a.upper(), b.upper(), c.upper(), 1, 3, hold, [(1, "\u21e7"), (3, "?123")], ' capslock="0" revert_layout="1"') \
        + rows(3, hold[0], hold[1], hold[2], 4, 1, None, [(1, "ABC"), (4, "{[=")]) + rows(4, hold[0], "{}[]()<>|", "%^=\\~`?", 3, 1, None, [(1, "ABC"), (3, "?123")])


def own_tools():
    """Files, installing, the terminal, single partitions, settings and the lock"""
    o = ""
    ready = [("tw_operation_state", "1")]
    bg = '<background color="%s"/>' % BG
    home = key("home", ("page", "nx_load"))

    # ---- files: a finger on a folder opens it, on a file asks what to do with it
    b = base("{@nx_m_files}", "", "nx_home") + text("%tw_file_location1%", 72, 220, "nx_small", SOFT, None, 0)
    places = [("{@nx_f_tab}", "/sdcard"), ("{@nx_f_sd}", "/external_sd"), ("USB", "/usb_otg"), ("{@nx_f_all}", "/")]
    for i, (n, w) in enumerate(places):
        b += '<button><fill color="#12151E"/><highlight color="#FFFFFF22"/>%s%s</button>' % (PLACE % (72 + i * 237, 320, 225, 92), act(("set", "tw_file_location1=" + w))) + text(n, 72 + i * 237 + 112, 344, "nx_tab")
    clip, nothing = ["file:" + HOME + "is.clip"], ["!file:" + HOME + "is.clip"]
    for h, c in ((1140, clip), (1440, nothing)):
        b += folder_list(436, h, "tw_file_location1", "tw_filename1", "tw_selection1").replace("<fileselector>", "<fileselector>" + cond(c))
    b += pill(1600, "{@nx_f_put}", [("set", 'nx_do=file-put "%tw_file_location1%"'), ("set", "nx_t={@nx_f_put}"), ("set", "nx_back=nx_files"), ("page", "nx_run")], "nx_main", "#0B0D14", clip)
    b += pill(1752, "{@nx_f_noput}", [("cmd", "rm -f /tmp/nx/is.clip"), ("page", "nx_files")], c=clip)
    o += page("nx_files", b + do([("set", "tw_operation_state=0"), ("cmd", '/sbin/nx kind "%tw_filename1%"'), ("page", "nx_filelook")], [("tw_filename1", "modified")]).replace('var2="modified"', 'op="modified"'))
    o += page("nx_filelook", bg + do(go("nx_file"), ready))
    ask_file = lambda what, k, danger=False: ask(what, k, k + "_a", k + "_b", danger, "nx_file")
    b = base("{@nx_f_one}", "", "nx_files") + text("%tw_selection1%", 72, 220, "nx_small", SOFT, None, 0)
    z, im, other = ["file:" + HOME + "is.fzip"], ["file:" + HOME + "is.fimg"], ["file:" + HOME + "is.fother"]
    b += row(0, "nx_i_install", "{@nx_z_go}", "{@nx_z_go2}", go("nx_zip"), c=z)
    b += row(0, "nx_i_chip", "{@nx_w_go}", "{@nx_w_go2}", go("nx_img"), c=im)
    b += row(0, "nx_i_eye", "{@nx_f_read}", "{@nx_f_read2}", look("file-read", "nx_f_read", "nx_file"), c=other)
    b += row(1, "nx_i_snap", "{@nx_f_copy}", "{@nx_f_copy2}", [("cmd", "/sbin/nx file-mark copy"), ("page", "nx_files")])
    b += row(2, "nx_i_back", "{@nx_f_move}", "{@nx_f_move2}", [("cmd", "/sbin/nx file-mark move"), ("page", "nx_files")])
    b += row(3, "nx_i_health", "{@nx_f_sum}", "{@nx_f_sum2}", look("file-sum", "nx_f_sum", "nx_file"))
    b += row(4, "nx_i_erase", "{@nx_f_rm}", "{@nx_f_rm2}", ask_file("file-rm", "nx_f_rm", True))
    o += page("nx_file", b)

    # ---- installing a ZIP
    chosen = [("set", "tw_file=%tw_selection1%"), ("set", "tw_filename=%tw_filename1%"), ("set", "tw_zip_location=%tw_file_location1%")]
    b = base("{@nx_z_go}", "", "nx_file") + text("%tw_selection1%", 72, 370, "nx_latin", INK, None, 0) + side("{@nx_z_a}", 72, 450, "nx_body", "#C3C7D3") + side("{@nx_z_b}", 72, 516, "nx_body", "#C3C7D3")
    b += '<image><image resource="nx_edge_ice"/><placement x="0" y="800"/></image>'
    b += pill(1330, "{@nx_do_it}", [("queueclear", "")] + chosen + [("queuezip", ""), ("set", "tw_operation_state=0"), ("flash", "nx_flash")], "nx_main", "#0B0D14") + pill(1490, "{@nx_no}", go("nx_file"))
    o += page("nx_zip", b + home)
    bar = ('<progressbar><placement x="72" y="1800"/><resource empty="nx_bar_empty" full="nx_bar_full"/><data name="ui_progress" min="0" max="100"/></progressbar>')
    # no keys here: there is no way out of it while it writes
    b = bg + status() + side("{@nx_z_now}", 72, 100, "nx_title") + side("{@nx_busy}", 72, 196, "nx_small", SOFT) + window(270, 1490) + bar
    after = lambda t, back: [("set", "nx_t={@%s}" % t), ("set", "nx_back=" + back), ("page", "nx_done")]
    o += page("nx_flash", b + do(after("nx_z_now", "nx_files"), ready))

    # ---- an image to a partition
    b = base("{@nx_w_go}", "", "nx_file") + text("%tw_selection1%", 72, 220, "nx_small", SOFT, None, 0) + side("{@nx_w_where}", 72, 340, "nx_strong") + parts_list("flashimg", '<data name="tw_flash_partition"/>', 420, 860)
    o += page("nx_img", do(chosen + [("set", "tw_flash_partition=")]) + b + pill(1420, "{@nx_do_it}", go("nx_imgrun"), "nx_red", "#FFFFFF", [("tw_flash_partition", "!=", "")]) + pill(1580, "{@nx_no}", go("nx_file")))

    def job(name, title, start, done_t, back):
        b = bg + status() + side("{@%s}" % title, 72, 100, "nx_title") + side("{@nx_busy}", 72, 196, "nx_small", SOFT) + window(270, 1490) + bar
        return page(name, b + do([("set", "tw_operation_state=0")] + start) + do(after(done_t, back), ready))

    o += job("nx_imgrun", "nx_w_go", [("flashimage", "")], "nx_w_go", "nx_files")

    # ---- from the computer
    b = base("{@nx_i_pc}", "", "nx_install") + side("{@nx_sl1}", 72, 380, "nx_strong") + side("{@nx_sl2}", 72, 470, "nx_body", SOFT) + text("adb sideload file.zip", 540, 640, "nx_mono", "#C3C7D3")
    o += page("nx_side", b + moving("light", 0, 900, 14) + pill(1500, "{@nx_sl_go}", go("nx_siderun"), "nx_main", "#0B0D14"))
    b = bg + status() + side("{@nx_i_pc}", 72, 100, "nx_title") + side("{@nx_sl_wait}", 72, 196, "nx_small", SOFT) + window(270, 1340) + pill(1660, "{@nx_no}", [("adbsideloadcancel", "")])
    o += page("nx_siderun", b + do([("set", "tw_operation_state=0"), ("adbsideload", "")]) + do(after("nx_i_pc", "nx_install"), ready))

    # ---- the terminal
    b = bg + status() + side("{@nx_m_term}", 72, 84, "nx_strong") + '<terminal>%s<background color="%s"/><fastscroll linecolor="#00000000" rectcolor="#5A6072" w="40" linew="0" rectw="6" recth="90"/><font resource="nx_mono" spacing="3" color="%s"/></terminal>' % (PLACE % (24, 160, 1032, 990), BG, INK)
    special = [("k:29", "Ctrl"), ("c:27", "Esc"), ("c:9", "Tab"), ("k:105", "\u2190"), ("k:108", "\u2193"), ("k:103", "\u2191"), ("k:106", "\u2192")]
    b += keys(0, 1164, "".join('<keylabel key="0:%s" text="%s"/>' % x for x in special) + '<layout1><keysize height="96" width="154"/><row1 %s/></layout1>' % " ".join('key%02d="%d:%s"' % (i + 1, 155 if i < 2 else 154, k) for i, (k, _) in enumerate(special)), "nx_tab", 96)
    b += keys(0, 1270, letters())
    o += page("nx_term", b + key("back", ("page", "nx_leave")) + key("home", ("page", "nx_leave")) + '<action><touch x="0" y="0" w="700" h="150"/>%s</action>' % act(("page", "nx_leave")))

    # ---- single partitions
    b = base("{@nx_a_mnt}", "{@nx_a_mnt2}", "nx_adv") + parts_list("mount", "", 330, 1400)
    o += page("nx_mount", b)
    b = base("{@nx_m_parts}", "{@nx_m_parts2}", "nx_tools")
    b += row(0, "nx_i_snap", "{@nx_p_new}", "{@nx_p_new2}", go("nx_bk")) + row(1, "nx_i_back", "{@nx_p_old}", "{@nx_p_old2}", [("set", "nx_back=nx_parts"), ("page", "restore")])
    o += page("nx_parts", b)
    b = base("{@nx_p_new}", "{@nx_p_pick}", "nx_parts") + parts_list("backup_total", '<data name="tw_backup_list"/>', 330, 1080)
    o += page("nx_bk", do([("set", "tw_encrypt_backup=0"), ("set", "tw_backup_name={@auto_gen}"), ("set", "tw_fileexists=0")]) + b + pill(1500, "{@nx_do_it}", go("nx_bkrun"), "nx_main", "#0B0D14", [("tw_backup_list", "!=", "")]))
    o += job("nx_bkrun", "nx_p_new", [("nandroid", "backup")], "nx_p_new", "nx_parts")
    # the program goes to restore_prep by itself, once it knows the folder
    o += page("restore", bg + do([("checkbackupfolder", "")]))
    b = base("{@nx_p_old}", "{@nx_p_which}", "nx_parts") + folder_list(330, 1400, "tw_backups_folder_fm", "tw_restore", "tw_restore_name", ' nav="0" extn=".ab"')
    o += page("restore_prep", b + do([("readBackup", ""), ("page", "nx_rs")], [("tw_restore", "modified")]).replace('var2="modified"', 'op="modified"'))
    b = base("{@nx_p_old}", "", "restore") + text("%tw_restore_name%", 72, 220, "nx_small", SOFT, None, 0) + parts_list("restore", '<data name="tw_restore_list" selectedlist="tw_restore_selected"/>', 330, 960)
    o += page("nx_rs", b + side("{@nx_p_over}", 72, 1360, "nx_body", "#FFA49C") + pill(1500, "{@nx_do_it}", go("nx_rsrun"), "nx_red", "#FFFFFF", [("tw_restore_selected", "!=", "")]))
    o += job("nx_rsrun", "nx_p_old", [("nandroid", "restore")], "nx_p_old", "nx_parts")

    # ---- settings of the recovery itself
    b = base("{@nx_a_set}", "{@nx_a_set2}", "nx_adv") + side("{@nx_s_light}", 72, 350, "nx_strong")
    for i, n in enumerate((10, 35, 65, 100)):
        a = [("set", "tw_brightness_pct=%d" % n), ("set", "tw_brightness=%tw_brightness_max%"), ("compute", "tw_brightness*%d" % n), ("compute", "tw_brightness/100"), ("setbrightness", "%tw_brightness%")]
        x = 72 + i * 237
        for c, back, ink in (([("tw_brightness_pct", str(n))], INK, "#0B0D14"), ([("tw_brightness_pct", "!=", str(n))], "#12151E", INK)):
            b += '<button>%s<fill color="%s"/><highlight color="#FFFFFF22"/>%s%s</button>' % (cond(c), back, PLACE % (x, 430, 225, 100), act(*a)) + text("%d%%" % n, x + 112, 456, "nx_tab", ink, c)
    y = 580

    def switch(i, icon, name, states):
        return "".join(row(i, "nx_i_" + icon, name, hint, [("set", v) for v in to], y, c) for c, hint, to in states)

    b += switch(0, "touch", "{@nx_s_vib}", [([("tw_button_vibrate", "0")], "{@nx_s_no}", ["tw_button_vibrate=40", "tw_keyboard_vibrate=20", "tw_action_vibrate=80"]),
                                            ([("tw_button_vibrate", "!=", "0")], "{@nx_s_yes}", ["tw_button_vibrate=0", "tw_keyboard_vibrate=0", "tw_action_vibrate=0"])])
    t = "tw_screen_timeout_secs"
    b += switch(1, "screen", "{@nx_s_off}", [([(t, "60")], "{@nx_s_1m}", [t + "=300"]), ([(t, "300")], "{@nx_s_5m}", [t + "=0"]), ([(t, "0")], "{@nx_s_never}", [t + "=60"]),
                                             ([(t, "!=", "0"), (t, "!=", "60"), (t, "!=", "300")], "%tw_screen_timeout_secs% s", [t + "=60"])])
    b += switch(2, "reset", "{@nx_s_24}", [([("tw_military_time", "1")], "{@nx_s_yes}", ["tw_military_time=0"]), ([("tw_military_time", "!=", "1")], "{@nx_s_no}", ["tw_military_time=1"])])
    b += row(3, "nx_i_key", "{@nx_lock}", "{@nx_lock2}", go("nx_pins"), y)
    o += page("nx_set", b)

    # ---- the lock: digits only, so nothing typed can be a command
    def pad(name, title, back, ok, hint=""):
        b = bg + status() + text(title, 540, 260, "nx_title") + text(hint, 540, 370, "nx_small", SOFT) + text("%nx_dots%", 540, 470, "nx_title")
        for i, d in enumerate("123456789<0>"):
            x, y = 180 + i % 3 * 240, 660 + i // 3 * 220
            a = {"<": [("set", "nx_pin="), ("set", "nx_dots=")], ">": ok}.get(d, [("set", "nx_pin=%nx_pin%" + d), ("set", "nx_dots=%nx_dots%*")])
            b += '<button><fill color="#12151E"/><highlight color="#FFFFFF33"/>%s%s</button>' % (PLACE % (x, y, 224, 204), act(*a)) + text({"<": "{@nx_l_clear}", ">": "{@nx_l_ok}"}.get(d, d), x + 112, y + (66 if d.isdigit() else 78), "nx_title" if d.isdigit() else "nx_strong", INK if d.isdigit() else SOFT)
        return page(name, b + back)

    o += pad("nx_pin", "{@nx_l_enter}", "", [("set", "tw_operation_state=0"), ("cmd", "/sbin/nx pin-try %nx_pin%"), ("page", "nx_pinlook")])
    clean = [("set", "nx_pin="), ("set", "nx_dots=")]
    o += page("nx_pinlook", bg + do(clean + [("set", "nx_open=1"), ("page", "nx_open")], ready + ["file:" + HOME + "is.unlocked"]) + do(clean + go("nx_pin"), ready + ["!file:" + HOME + "is.unlocked"]))
    b = base("{@nx_lock}", "{@nx_l_sub}", "nx_tools")
    on, off_ = ["file:" + HOME + "is.locked"], ["!file:" + HOME + "is.locked"]
    b += row(0, "nx_i_key", "{@nx_l_set}", "{@nx_l_set2}", clean + go("nx_pinnew"), c=off_) + row(0, "nx_i_key", "{@nx_l_drop}", "{@nx_l_drop2}", look("pin-off", "nx_l_drop", "nx_tools"), c=on)
    o += page("nx_pins", b)
    o += pad("nx_pinnew", "{@nx_l_new}", key("back", ("page", "nx_pins")), [("set", "nx_do=pin-set %nx_pin%")] + clean + [("set", "nx_open=1"), ("set", "nx_t={@nx_lock}"), ("set", "nx_back=nx_tools"), ("page", "nx_run")], "{@nx_l_four}")

    # ---- leaving
    o += page("nx_restart", bg + image("nx_logo", 540, 700) + do([("set", "need_reboot=1"), ("set", "tw_reboot_param=%tw_action_param%"), ("reboot", "%tw_action_param%")]))

    # ---- names the program itself goes to
    o += page("main", bg + do([("need_reboot", "%tw_reboot_param%")], [("need_reboot", "1")]) + do([("overlay", ""), ("page", "nx_load")], [("need_reboot", "!=", "1")]))
    for n, to in (("decrypt", "nx_load"), ("reapply_settings", "nx_load"), ("password_check", "nx_load"), ("magisk", "nx_load"), ("fox_lab", "nx_load"), ("clear_vars", "nx_load"), ("filemanagerlist", "nx_files"),
                  ("settings", "nx_set"), ("mount", "nx_mount"), ("terminal", "nx_term"), ("sideload", "nx_side"), ("reboot", "nx_power"), ("backup", "nx_bk"), ("wipe", "nx_resets")):
        o += page(n, bg + do(go(to)))
    o += page("system_readonly", bg + do([("mountsystemtoggle", "1"), ("set", "tw_page_done=1"), ("page", "main")]))
    two = [("tw_has_action2", "1")], [("tw_has_action2", "!=", "1")]
    act2 = do([("%tw_action%", "%tw_action_param%"), ("%tw_action2%", "%tw_action2_param%")], two[0]) + do([("%tw_action%", "%tw_action_param%")], two[1])
    b = bg + status() + side("{@nx_work}", 72, 100, "nx_title") + side("{@nx_busy}", 72, 196, "nx_small", SOFT) + window(270, 1490) + bar
    o += page("singleaction_page", b + do([("set", "tw_page_done=1")], ready) + act2)
    o += page("action_page", b + do([("overlay", "")] + after("nx_work", "nx_home"), ready) + act2)
    o += page("console", b + key("back", ("overlay", "")) + key("home", ("overlay", "")))
    return o


def resources():
    r = "".join('<font name="%s" filename="%s.ttf" size="%d"/>' % f for f in FONTS)
    r += "".join('<image name="%s" filename="Noxen/%s"/>' % (n, n) for n in IMAGES)
    return r + "".join('<animation name="%s" filename="Noxen/%s"/>' % (n, n) for n in MOVES)


FONTS = [("nx_huge", "GoogleSans-Medium", 112), ("nx_title", "GoogleSans-Medium", 60), ("nx_strong", "GoogleSans-Medium", 42), ("nx_body", "GoogleSans-Regular", 38), ("nx_tab", "GoogleSans-Medium", 34),
         ("nx_small", "GoogleSans-Regular", 31), ("nx_tiny", "GoogleSans-Regular", 28), ("nx_latin", "GoogleSans-Regular", 38), ("nx_latin2", "GoogleSans-Regular", 34), ("nx_mono", "FiraCode-Regular", 27),
         ("nx_num", "FiraCode-Regular", 30), ("nx_list", "DejaVuSans", 34), ("nx_both", "DejaVuSans", 40), ("nx_log", "DejaVuSans", 28)]
LATIN = ("nx_list", "nx_latin", "nx_latin2", "nx_mono", "nx_num", "nx_both", "nx_log")
IMAGES = ["nx_" + n for n in ("bar_empty bar_full edge_ice edge_amber edge_ember mark logo main pill red go og " + " ".join("i_" + x for x in
          "repair back snap install safe reset erase report more magic health card files space screen touch wifi usb power chip lamp key info eye on off".split())).split()]
MOVES = ["nx_light", "nx_rule", "nx_tick", "nx_cross"]


def xml():
    v = "".join('<variable name="%s" value="%s"/>' % x for x in [("nx_do", ""), ("nx_t", ""), ("nx_1", ""), ("nx_2", ""), ("nx_danger", "0"), ("nx_back", "nx_home"), ("nx_pin", ""), ("nx_dots", ""), ("nx_open", "0"), ("tw_filename1", ""), ("tw_backup_list", ""), ("tw_backups_folder_fm", "/tmp"), ("tw_restore_selected", "")] + [("nx_k%d" % i, "0") for i in range(1, 61)])
    return '<?xml version="1.0"?>\n<!-- NOXEN Recovery, GPLv3. Made by pages.py -->\n<recovery>\n<resources>%s</resources>\n<variables>%s</variables>\n<pages>\n%s</pages>\n</recovery>\n' % (resources(), v, own_tools() + pages())


def ui():
    """The first file the program reads: ours alone. live.xml is what the engine read"""
    f = "".join('<xml name="%s"%s/>' % (a, b) for a, b in (("/tmp/nx/live.xml", ' default="/twres/pages/noxen-values.xml"'), ("/twres/pages/noxen.xml", "")))
    return '<?xml version="1.0"?>\n<!-- NOXEN Recovery, GPLv3 -->\n<recovery><details><resolution width="1080" height="1920"/><themeversion>3</themeversion></details><include>%s</include></recovery>\n' % f


def splash():
    """The first thing on the screen, while the pages are read"""
    b = '<background color="%s"/>' % BG + image("nx_logo", 540, 700) + '<image><image resource="nx_edge_ice"/><placement x="0" y="920"/></image>'
    return ('<?xml version="1.0"?>\n<recovery><details><resolution width="1080" height="1920"/><themeversion>3</themeversion></details><resources>%s</resources>'
            '<variables/><pages>%s</pages></recovery>\n') % ("".join('<image name="%s" filename="Noxen/%s"/>' % (n, n) for n in ("nx_edge_ice", "nx_logo")), page("splash", b))


def values():
    """What stands in the pages' places until the system was read"""
    v = "".join('<variable name="nx_v_%s" value="%s"/>' % x for x in [("ver", "-"), ("kernel", "-"), ("free", "-"), ("all", "-"), ("bar", "12"), ("snap", "-"), ("job", "-"), ("tries", "0"), ("owner", ""), ("tz", "-")])
    return '<?xml version="1.0"?>\n<recovery><variables>%s</variables></recovery>\n' % v
