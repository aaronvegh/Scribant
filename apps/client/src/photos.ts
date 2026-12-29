/**
 * Attaching from iOS's photo library and camera (decision 0142). The shell shows the system's
 * picker or camera, writes what it gives where only Rust reads it, and answers with ids; the
 * core attaches each by its id, as it does a file from the Open panel. The page never holds a
 * path, nor the photo's bytes.
 */

import * as bridge from "@scribant/bridge";
import type { ShellPicked, UploadView } from "@scribant/bridge";
import { msg } from "@scribant/ui/strings";

import { Said } from "./errors.ts";

/** The most files a message attaches: the core's `MAX_ATTACHMENTS`. */
export const MAX_ATTACHMENTS = 20;

/** Attaches what the picker or camera gave, if anything. */
function attach(account: string, picked: ShellPicked): Promise<readonly UploadView[]> {
  switch (picked.kind) {
    case "files":
      return bridge.attachPicked(
        account,
        picked.files.map((file) => file.id),
      );
    case "closed":
      return Promise.resolve([]);
    case "unavailable":
      return Promise.reject(new Said(msg("attach-camera-unavailable")));
  }
}

/** Shows the photo picker, for as many as the message has room for, and attaches what is chosen. */
export async function pickPhotos(account: string, attached: number): Promise<readonly UploadView[]> {
  const room = MAX_ATTACHMENTS - attached;
  if (room < 1) throw new Said(msg("attach-too-many", { most: MAX_ATTACHMENTS }));
  return attach(account, await bridge.shellPickPhotos({ limit: room }));
}

/** Shows the camera, and attaches the photo taken, named `name` (`attach-photo-name`). */
export async function takePhoto(account: string, attached: number, name: string): Promise<readonly UploadView[]> {
  if (attached >= MAX_ATTACHMENTS) throw new Said(msg("attach-too-many", { most: MAX_ATTACHMENTS }));
  return attach(account, await bridge.shellTakePhoto({ name }));
}

/** The most photos one choice uploads into a folder: the shell's bound on the picker. */
export const MAX_PICKED = 20;

/** Uploads into `parent` what the picker or camera gave, if anything (decision 0150). */
function upload(account: string, parent: string, picked: ShellPicked): Promise<readonly string[]> {
  switch (picked.kind) {
    case "files":
      return bridge.uploadPicked(
        account,
        parent,
        picked.files.map((file) => file.id),
      );
    case "closed":
      return Promise.resolve([]);
    case "unavailable":
      return Promise.reject(new Said(msg("attach-camera-unavailable")));
  }
}

/** Shows the photo picker, and uploads what is chosen into the folder `parent`. */
export async function uploadPhotos(account: string, parent: string): Promise<readonly string[]> {
  return upload(account, parent, await bridge.shellPickPhotos({ limit: MAX_PICKED }));
}

/** Shows the camera, and uploads the photo taken, named `name`, into the folder `parent`. */
export async function uploadPhoto(account: string, parent: string, name: string): Promise<readonly string[]> {
  return upload(account, parent, await bridge.shellTakePhoto({ name }));
}
