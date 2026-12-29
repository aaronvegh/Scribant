/**
 * Attachments for stories: a photo and a diagram, drawn in `story-images` so that screenshots
 * never change, and files of each kind, uploading, stopped and restricted. Stories only.
 */

import diagramUrl from "./story-images/whiteboard.svg?url";
import photoUrl from "./story-images/fjord.svg?url";
import type { Attachment, AttachmentUpload } from "./types.ts";

const images: Readonly<Record<string, string>> = {
  "0196a1e0-6000-7000-8000-000000000001": photoUrl,
  "0196a1e0-6000-7000-8000-000000000002": diagramUrl,
};

/** Where a story's file is drawn from. */
export function storyUrl(file: string): string {
  return images[file] ?? photoUrl;
}

function file(id: number, name: string, mediaType: string, size: number, more: Partial<Attachment> = {}): Attachment {
  return {
    id: `0196a1e0-6000-7000-8000-${String(id).padStart(12, "0")}`,
    name,
    mediaType,
    size,
    thumbnail: false,
    width: null,
    height: null,
    restricted: false,
    upload: null,
    ...more,
  };
}

function upload(sent: number, size: number, status: string, error: string | null = null): AttachmentUpload {
  return { id: "0196a1e0-7000-7000-8000-000000000001", sent, size, status, error };
}

export const photo = file(1, "Fjord at dusk.jpg", "image/jpeg", 2_480_000, { width: 640, height: 420 });
export const diagram = file(2, "Whiteboard.png", "image/png", 184_000, { width: 480, height: 320 });
export const contract = file(3, "Renewal contract v3.pdf", "application/pdf", 1_240_000);
export const budget = file(4, "Q4 budget.xlsx", "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet", 86_400);
export const archive = file(5, "Brand assets.zip", "application/zip", 48_300_000);
export const notes = file(6, "notes.txt", "text/plain", 912);
export const uploading = file(7, "Site survey.mov", "video/quicktime", 182_000_000, { upload: upload(76_440_000, 182_000_000, "sending") });
export const waiting = file(8, "Minutes.docx", "application/vnd.openxmlformats-officedocument.wordprocessingml.document", 64_000, { upload: upload(0, 64_000, "waiting") });
export const stopped = file(9, "Floor plan.pdf", "application/pdf", 3_100_000, { upload: upload(1_200_000, 3_100_000, "failed", "the file could not be read") });
export const restricted = file(10, "", "", 0, { name: null, mediaType: null, size: null, restricted: true });
