/**
 * Attachments (decision 0076), as in Mac mail and Messages: a file is a chip with its kind's
 * icon, its name and its size; an image under a message is its thumbnail. Pressing an image
 * shows it larger; pressing another file opens it in its default app. Each has a menu, from
 * its ⌄ button or a right-click, to open it or save a copy where the person chooses.
 *
 * While this device uploads a file, its chip says how far along, and if it stopped, why, with
 * Try Again. A file the reader may not see is a quiet "Restricted file" (spec 4.5). In a
 * composer each chip has a button to take it out.
 */

import {
  ChevronDown,
  File,
  FileArchive,
  FileAudio,
  FileImage,
  FileSpreadsheet,
  FileText,
  FileVideo,
  Lock,
  X,
  type LucideIcon,
} from "lucide-react";
import { useState, type ReactNode } from "react";
import { useLocale, VisuallyHidden } from "react-aria";
import { Button as AriaButton, ProgressBar } from "react-aria-components";

import { Button } from "../button/Button.tsx";
import { useChat } from "../chat/environment.tsx";
import { Sheet } from "../dialog/Dialog.tsx";
import { useStrings } from "../l10n/Strings.tsx";
import { Menu, MenuItem, MenuTrigger } from "../menu/Menu.tsx";
import { usePressMenu } from "../menu/PressMenu.tsx";
import { useStacked } from "../shell/Column.tsx";
import { isImage, type Attachment } from "./types.ts";

import "../controls.css";
import "./attachments.css";

/** The icon for a kind of file. */
export function fileIcon(mediaType: string | null): LucideIcon {
  const type = mediaType ?? "";
  if (type.startsWith("image/")) return FileImage;
  if (type.startsWith("video/")) return FileVideo;
  if (type.startsWith("audio/")) return FileAudio;
  if (/zip|compressed|x-tar|gzip|x-7z|x-rar/u.test(type)) return FileArchive;
  if (/spreadsheet|excel|csv/u.test(type)) return FileSpreadsheet;
  if (type === "application/pdf" || type.startsWith("text/") || /word|document|rtf|presentation/u.test(type)) return FileText;
  return File;
}

/** A size in words, as the Finder gives it: decimal units, "1.2 MB". */
export function useFileSize(): (bytes: number) => string {
  const { locale } = useLocale();
  return (bytes) => {
    const units = ["byte", "kilobyte", "megabyte", "gigabyte", "terabyte"] as const;
    let value = bytes;
    let unit = 0;
    while (value >= 1000 && unit < units.length - 1) {
      value /= 1000;
      unit += 1;
    }
    return new Intl.NumberFormat(locale, {
      style: "unit",
      unit: units[unit],
      unitDisplay: unit === 0 ? "long" : "short",
      maximumFractionDigits: unit === 0 || value >= 100 ? 0 : 1,
    }).format(value);
  };
}

export interface AttachmentChipProps {
  readonly attachment: Attachment;
  /** In a composer: takes it out. */
  readonly onRemove?: () => void;
  /** Shows an image larger; other files open in their default app, or on iOS in the viewer. */
  readonly onPreview?: () => void;
}

/** One file, as a chip. */
export function AttachmentChip({ attachment, onRemove, onPreview }: AttachmentChipProps): ReactNode {
  const t = useStrings();
  const { files } = useChat();
  const size = useFileSize();
  const [menuOpen, setMenuOpen] = useState(false);
  const name = attachment.name ?? t("attachment-restricted");
  const upload = attachment.upload;
  const Icon = attachment.restricted ? Lock : fileIcon(attachment.mediaType);
  const usable = !attachment.restricted && files !== undefined;
  // In iOS's stack every file opens in Docs' viewer, pushed over what it is in (decision 0151).
  const stacked = useStacked();
  const image = isImage(attachment.mediaType) && usable && !stacked;
  // The same items in the ▾ menu and, under iOS's shell, a long press's system menu (decision
  // 0133).
  const press = usePressMenu({ enabled: usable });
  const items = usable ? (
    <>
      <MenuItem id="open" onAction={() => files.open(attachment.id)}>
        {t("attachment-open")}
      </MenuItem>
      <MenuItem id="save" onAction={() => files.save(attachment.id)}>
        {t("attachment-save")}
      </MenuItem>
    </>
  ) : null;
  const open = () => {
    if (!usable) return;
    if (image && onPreview !== undefined) onPreview();
    else files.open(attachment.id);
  };
  const percent = upload === null || upload.size === 0 ? 0 : Math.min(100, Math.round((upload.sent / upload.size) * 100));
  const detail =
    upload === null
      ? attachment.size === null
        ? null
        : size(attachment.size)
      : upload.status === "failed"
        ? t("attachment-stopped")
        : upload.status === "waiting"
          ? t("attachment-waiting")
          : t("attachment-uploading", { percent });

  return (
    <div
      className="cl-attachment"
      {...press.pressProps}
      data-restricted={attachment.restricted || undefined}
      data-failed={upload?.status === "failed" || undefined}
      onContextMenu={(event) => {
        if (usable) {
          event.preventDefault();
          setMenuOpen(true);
        }
      }}
    >
      <AriaButton className="cl-attachment-main" isDisabled={!usable} onPress={open}>
        {image && files !== undefined ? (
          <img className="cl-attachment-thumb" src={files.url(attachment.id, attachment.thumbnail)} alt="" draggable={false} />
        ) : (
          <Icon className="cl-attachment-icon" aria-hidden="true" focusable="false" />
        )}
        <span className="cl-attachment-text">
          <span className="cl-attachment-name">
            {name}
            {detail !== null && <VisuallyHidden elementType="span">{t("attachment-detail-separator")}</VisuallyHidden>}
          </span>
          {detail !== null && <span className="cl-attachment-detail">{detail}</span>}
        </span>
      </AriaButton>
      {upload !== null && upload.status !== "failed" && (
        <ProgressBar className="cl-attachment-progress" aria-label={t("attachment-uploading-name", { name })} value={percent} isIndeterminate={upload.status === "waiting"}>
          <span className="cl-attachment-progress-fill" style={{ inlineSize: `${percent}%` }} />
        </ProgressBar>
      )}
      {upload?.status === "failed" && files !== undefined && (
        <AriaButton className="cl-attachment-retry" onPress={() => files.retry(upload.id)}>
          {t("attachment-try-again")}
        </AriaButton>
      )}
      {usable && (
        <MenuTrigger isOpen={menuOpen} onOpenChange={setMenuOpen}>
          <AriaButton className="cl-attachment-button" aria-label={t("attachment-more", { name })}>
            <ChevronDown className="cl-attachment-button-icon" aria-hidden="true" focusable="false" />
          </AriaButton>
          <Menu aria-label={t("attachment-more", { name })}>{items}</Menu>
        </MenuTrigger>
      )}
      {usable && press.read(items)}
      {onRemove !== undefined && (
        <AriaButton className="cl-attachment-button" aria-label={t("attachment-remove", { name })} onPress={onRemove}>
          <X className="cl-attachment-button-icon" aria-hidden="true" focusable="false" />
        </AriaButton>
      )}
    </div>
  );
}

export interface AttachmentListProps {
  readonly attachments: readonly Attachment[];
  /**
   * `message`: images as thumbnails, then the other files as chips, under a message or in a
   * mail item. `composer`: every file a chip, each with a button to take it out.
   */
  readonly variant: "message" | "composer";
  readonly onRemove?: (file: string) => void;
}

/** A message's or a composer's files. */
export function AttachmentList({ attachments, variant, onRemove }: AttachmentListProps): ReactNode {
  const t = useStrings();
  const { files } = useChat();
  const [previewing, setPreviewing] = useState<Attachment | null>(null);
  // In iOS's stack an image opens in Docs' viewer, as every file does, not over the page (decision 0151).
  const stacked = useStacked();
  if (attachments.length === 0) return null;
  const shownAsImage = (a: Attachment) => variant === "message" && !a.restricted && files !== undefined && isImage(a.mediaType);
  const images = attachments.filter(shownAsImage);
  const others = attachments.filter((a) => !shownAsImage(a));
  return (
    <div className="cl-attachments" data-variant={variant} role="group" aria-label={t("attachments-label")}>
      {images.length > 0 && files !== undefined && (
        <div className="cl-attachment-images">
          {images.map((a) => (
            <ImageTile key={a.id} attachment={a} onPreview={() => (stacked ? files.open(a.id) : setPreviewing(a))} />
          ))}
        </div>
      )}
      {others.length > 0 && (
        <div className="cl-attachment-chips">
          {others.map((a) => (
            <AttachmentChip
              key={a.id}
              attachment={a}
              onPreview={() => setPreviewing(a)}
              {...(onRemove === undefined ? {} : { onRemove: () => onRemove(a.id) })}
            />
          ))}
        </div>
      )}
      {previewing !== null && (
        <ImagePreview
          attachment={previewing}
          onClose={() => setPreviewing(null)}
        />
      )}
    </div>
  );
}

/** An image under a message: its thumbnail, which shows it larger. */
function ImageTile({ attachment, onPreview }: { readonly attachment: Attachment; readonly onPreview: () => void }): ReactNode {
  const t = useStrings();
  const { files } = useChat();
  const [menuOpen, setMenuOpen] = useState(false);
  const press = usePressMenu({ enabled: files !== undefined });
  if (files === undefined) return null;
  const items = (
    <>
      <MenuItem id="open" onAction={() => files.open(attachment.id)}>
        {t("attachment-open")}
      </MenuItem>
      <MenuItem id="save" onAction={() => files.save(attachment.id)}>
        {t("attachment-save")}
      </MenuItem>
    </>
  );
  const name = attachment.name ?? "";
  const upload = attachment.upload;
  return (
    <div
      className="cl-attachment-image"
      {...press.pressProps}
      data-uploading={upload !== null || undefined}
      onContextMenu={(event) => {
        event.preventDefault();
        setMenuOpen(true);
      }}
    >
      <AriaButton className="cl-attachment-image-button" onPress={onPreview} aria-label={t("attachment-show", { name })}>
        <img
          className="cl-attachment-image-img"
          src={files.url(attachment.id, attachment.thumbnail)}
          alt={name}
          draggable={false}
        />
      </AriaButton>
      {upload !== null && upload.status === "failed" && (
        <AriaButton className="cl-attachment-retry cl-attachment-image-retry" onPress={() => files.retry(upload.id)}>
          {t("attachment-try-again")}
        </AriaButton>
      )}
      <MenuTrigger isOpen={menuOpen} onOpenChange={setMenuOpen}>
        <AriaButton className="cl-attachment-button cl-attachment-image-more" aria-label={t("attachment-more", { name })}>
          <ChevronDown className="cl-attachment-button-icon" aria-hidden="true" focusable="false" />
        </AriaButton>
        <Menu aria-label={t("attachment-more", { name })}>{items}</Menu>
      </MenuTrigger>
      {press.read(items)}
    </div>
  );
}

/** An image shown larger, with Open and Save As. */
function ImagePreview({ attachment, onClose }: { readonly attachment: Attachment; readonly onClose: () => void }): ReactNode {
  const t = useStrings();
  const { files } = useChat();
  if (files === undefined) return null;
  const name = attachment.name ?? "";
  return (
    <Sheet
      title={name}
      isOpen
      onOpenChange={(open) => {
        if (!open) onClose();
      }}
      footer={
        <>
          <Button variant="secondary" onPress={() => files.save(attachment.id)}>
            {t("attachment-save")}
          </Button>
          <Button variant="primary" onPress={() => files.open(attachment.id)}>
            {t("attachment-open")}
          </Button>
        </>
      }
    >
      <img className="cl-attachment-preview" src={files.url(attachment.id, false)} alt={name} draggable={false} />
    </Sheet>
  );
}
