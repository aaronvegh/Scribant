/**
 * Storybook for the component library (spec 9.2, decision 0016). Every story is also a test:
 * Storybook's Vitest addon runs it in WebKit with axe and a screenshot per theme and size class
 * (see vitest.config.ts).
 */

import type { StorybookConfig } from "@storybook/react-vite";

const config: StorybookConfig = {
  framework: "@storybook/react-vite",
  stories: ["../src/**/*.stories.tsx"],
  addons: ["@storybook/addon-a11y", "@storybook/addon-vitest"],
  core: {
    // Nothing leaves the machine: Storybook's usage telemetry and its update checks are off.
    disableTelemetry: true,
    disableWhatsNewNotifications: true,
  },
};

export default config;
