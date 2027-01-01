/** Explicit device-local saves, outside project files. Storage errors must leave the editor intact. */
import { validGoal, type AdaptationGoal } from "../../types/adaptation";
const prefix = "nw:inspiration:1:";

export interface Note {
  id: string;
  text: string;
  cue: string;
  updated: number;
  goal?: AdaptationGoal;
}

export function readNotes(): Note[] {
  const notes: Note[] = [];
  for (const key of Object.keys(localStorage)) {
    if (!key.startsWith(prefix)) continue;
    const raw = localStorage.getItem(key);
    if (!raw) continue;
    let note: Note;
    try { note = JSON.parse(raw); } catch { continue; }
    if (note && typeof note.id === "string" && prefix + note.id === key &&
        typeof note.text === "string" && typeof note.cue === "string" && Number.isFinite(note.updated)) {
      if (!validGoal(note.goal)) delete note.goal;
      notes.push(note);
    }
  }
  return notes.sort((a, b) => b.updated - a.updated);
}

export function saveNote(note: Note): Note {
  const saved = { ...note, id: note.id || crypto.randomUUID(), updated: Date.now() };
  localStorage.setItem(prefix + saved.id, JSON.stringify(saved));
  return saved;
}

export function removeNote(note: Note) {
  localStorage.removeItem(prefix + note.id);
}
