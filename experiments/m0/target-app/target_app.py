#!/usr/bin/env python3
"""A small GTK app with known controls. Every change is written to a JSON file
so a test can check what really happened instead of trusting the agent."""
import hashlib
import json
import os
import sys

import gi

gi.require_version("Gtk", "3.0")
from gi.repository import Gtk  # noqa: E402

state = {"printer": "", "saved": None, "duplex": False, "dialog_open": False}


def write():
    with open(sys.argv[1], "w") as f:
        json.dump(state, f, ensure_ascii=False)


def draw_word(area, cr):
    """Drawn as pixels only: it is not in the accessibility tree."""
    cr.set_source_rgb(0.1, 0.1, 0.35)
    cr.paint()
    cr.set_source_rgb(1, 1, 1)
    cr.set_font_size(34)
    cr.move_to(20, 46)
    cr.show_text(sys.argv[2])


def on_choose(_button):
    dialog = Gtk.FileChooserDialog(title="Choose a document", transient_for=win)
    dialog.add_buttons("Cancel", Gtk.ResponseType.CANCEL, "Open", Gtk.ResponseType.OK)
    if dialog.run() == Gtk.ResponseType.OK:
        with open(dialog.get_filename(), "rb") as f:
            state["document_sha256"] = hashlib.sha256(f.read()).hexdigest()
        document.set_text("Document: " + os.path.basename(dialog.get_filename()))
    dialog.destroy()
    write()


def on_save(_button):
    state["saved"] = state["printer"]
    state["dialog_open"] = True
    write()
    dialog = Gtk.Dialog(title="Choose connection type", transient_for=win)
    dialog.get_content_area().add(Gtk.Label(label="How is the printer connected?"))
    dialog.add_button("USB", 1)
    dialog.add_button("Network", 2)
    dialog.show_all()
    dialog.move(520, 330)


win = Gtk.Window(title="Printer Setup")
win.set_default_size(420, 300)
box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=8, margin=12)
win.add(box)

entry = Gtk.Entry()
entry.get_accessible().set_name("Printer name")
entry.connect("changed", lambda e: (state.update(printer=e.get_text()), write()))
box.add(entry)

secret = Gtk.Entry(visibility=False, text="hunter2")
secret.get_accessible().set_name("Admin password")
box.add(secret)

duplex = Gtk.CheckButton(label="Print on both sides")
duplex.connect("toggled", lambda b: (state.update(duplex=b.get_active()), write()))
box.add(duplex)

area = Gtk.DrawingArea()
area.set_size_request(380, 66)
area.connect("draw", draw_word)
box.add(area)

save = Gtk.Button(label="Save")
save.connect("clicked", on_save)
box.add(save)

if os.environ.get("M0_ATTACH"):
    choose = Gtk.Button(label="Choose document")
    choose.connect("clicked", on_choose)
    box.add(choose)
    document = Gtk.Label(label="Document: none")
    box.add(document)

win.connect("destroy", Gtk.main_quit)
win.show_all()
win.move(60, 60)
write()
Gtk.main()
