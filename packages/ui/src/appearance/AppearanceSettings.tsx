/**
 * The Appearance settings (spec 9.7, decisions 0046 and 0105): the themes as cards with a small
 * picture of each, then the mode (light, dark, or following the system), the density and the
 * accent. Each change applies at once; the caller saves it. The app shows them in the Settings
 * window (decision 0047).
 *
 * Every theme has a light and a dark mode, so the cards are one choice and the mode another. Each
 * card pictures its theme in the mode on screen.
 *
 * Every picture is drawn by the theme itself: each card's preview, and each accent's swatch,
 * sets `data-theme` and `data-accent` and reads the tokens like any component.
 */

import type { AccentId, Theme, ThemeFamily } from "@scribant/tokens";
import { ACCENTS } from "@scribant/tokens";
import { useId, type ReactNode } from "react";
import { Radio as AriaRadio, RadioGroup as AriaRadioGroup } from "react-aria-components";

import { useStrings } from "../l10n/Strings.tsx";
import { msg, type Message } from "../l10n/strings.ts";
import { SegmentedControl } from "../segmented/SegmentedControl.tsx";
import {
  accentFor,
  chooseAccent,
  MODES,
  resolveAppearance,
  type AppearanceChoice,
  type Density,
  type ThemeMode,
  type Scheme,
} from "./appearance.ts";

import "../checkbox/checkbox.css";
import "../radio/radio.css";
import "./appearance.css";

/** The built-in themes' names and descriptions. A theme not here shows its own name. */
const THEME_TEXT: Readonly<Record<string, { readonly name: Message; readonly description: Message }>> = {
  fjord: { name: msg("theme-fjord"), description: msg("theme-fjord-description") },
  paper: { name: msg("theme-paper"), description: msg("theme-paper-description") },
  plasma: { name: msg("theme-plasma"), description: msg("theme-plasma-description") },
  mac: { name: msg("theme-mac"), description: msg("theme-mac-description") },
  classic: { name: msg("theme-classic"), description: msg("theme-classic-description") },
};

const MODE_NAMES: Readonly<Record<ThemeMode, Message>> = {
  auto: msg("appearance-mode-auto"),
  light: msg("appearance-mode-light"),
  dark: msg("appearance-mode-dark"),
};

const ACCENT_NAMES: Readonly<Record<AccentId, Message>> = {
  terracotta: msg("accent-terracotta"),
  teal: msg("accent-teal"),
  blue: msg("accent-blue"),
  violet: msg("accent-violet"),
  lime: msg("accent-lime"),
};

export interface AppearanceSettingsProps {
  readonly value: AppearanceChoice;
  readonly onChange: (next: AppearanceChoice) => void;
  /** The themes to choose from: the built-in ones, in order. */
  readonly themes: readonly ThemeFamily[];
  /** The system's setting now, which says the mode shown while following it. */
  readonly system: Scheme;
  /** The theme for an id not known. */
  readonly fallback: ThemeFamily;
}

export function AppearanceSettings({ value, onChange, themes, system, fallback }: AppearanceSettingsProps): ReactNode {
  const t = useStrings();
  const ids = { mode: useId(), density: useId(), accent: useId() };
  const shown = resolveAppearance(value, themes, system, fallback);
  const scheme = shown.theme.scheme;

  return (
    <div className="cl-appearance">
      <AriaRadioGroup
        className="cl-appearance-themes"
        aria-label={t("appearance-theme")}
        value={shown.family.id}
        onChange={(theme) => onChange({ ...value, theme })}
      >
        {themes.map((family) => (
          <ThemeCard key={family.id} family={family} theme={family[scheme]} accent={accentFor(value, family)} />
        ))}
      </AriaRadioGroup>

      <div className="cl-appearance-row">
        <span id={ids.mode}>{t("appearance-mode")}</span>
        <SegmentedControl
          aria-labelledby={ids.mode}
          options={MODES.map((mode) => ({ id: mode, label: t(MODE_NAMES[mode]) }))}
          value={value.mode}
          onChange={(mode) => onChange({ ...value, mode: MODES.find((m) => m === mode) ?? "auto" })}
        />
      </div>

      <div className="cl-appearance-row">
        <span id={ids.density}>{t("appearance-density")}</span>
        <SegmentedControl
          aria-labelledby={ids.density}
          options={[
            { id: "comfortable", label: t("appearance-comfortable") },
            { id: "compact", label: t("appearance-compact") },
          ]}
          value={value.density}
          onChange={(density) => onChange({ ...value, density: density as Density })}
        />
      </div>

      <div className="cl-appearance-row">
        <span id={ids.accent}>{t("appearance-accent")}</span>
        <AriaRadioGroup
          className="cl-swatches"
          orientation="horizontal"
          aria-labelledby={ids.accent}
          value={shown.accent ?? shown.family.accent}
          onChange={(id) => {
            const accent = ACCENTS.find((a) => a === id);
            if (accent !== undefined) {
              onChange(chooseAccent(value, accent, shown.family));
            }
          }}
        >
          {ACCENTS.map((accent) => (
            <AriaRadio
              key={accent}
              value={accent}
              className="cl-swatch"
              aria-label={
                accent === shown.family.accent
                  ? t("appearance-own-accent", { accent: t(ACCENT_NAMES[accent]) })
                  : t(ACCENT_NAMES[accent])
              }
            >
              <span
                className="cl-swatch-dot"
                data-theme={shown.theme.id}
                {...(accent === shown.family.accent ? {} : { "data-accent": accent })}
                aria-hidden="true"
              />
            </AriaRadio>
          ))}
        </AriaRadioGroup>
      </div>
    </div>
  );
}

interface ThemeCardProps {
  readonly family: ThemeFamily;
  /** The mode of it to picture: the one on screen. */
  readonly theme: Theme;
  readonly accent: AccentId | null;
}

function ThemeCard({ family, theme, accent }: ThemeCardProps): ReactNode {
  const t = useStrings();
  const description = useId();
  const text = THEME_TEXT[family.id];
  const name = text === undefined ? family.name : t(text.name);
  // Drawn in the theme, with the accent it would have.
  const themed = { "data-theme": theme.id, ...(accent === null ? {} : { "data-accent": accent }) };
  return (
    <AriaRadio
      value={family.id}
      className="cl-theme-card"
      aria-label={name}
      {...(text === undefined ? {} : { "aria-describedby": description })}
    >
      <span className="cl-theme-preview" {...themed} aria-hidden="true">
        <span className="cl-theme-preview-bar">
          <span className="cl-theme-preview-pill" data-chosen="" />
          <span className="cl-theme-preview-pill" />
          <span className="cl-theme-preview-pill" />
        </span>
        <span className="cl-theme-preview-tiles">
          {[0, 1, 2].map((i) => (
            <span key={i} className="cl-theme-preview-tile">
              <span className="cl-theme-preview-heading" />
              <span className="cl-theme-preview-line" />
              <span className="cl-theme-preview-line cl-theme-preview-short" />
              <span className="cl-theme-preview-button" />
            </span>
          ))}
        </span>
      </span>
      <span className="cl-theme-card-name" aria-hidden="true">
        <span className="cl-radio-ring" />
        <span className="cl-theme-name" data-theme={theme.id}>
          {name}
        </span>
      </span>
      {text !== undefined && (
        <span id={description} className="cl-theme-description">
          {t(text.description)}
        </span>
      )}
    </AriaRadio>
  );
}
