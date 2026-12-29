/**
 * The Scribant component library (spec 9.2). Each component is on React Aria and reads every
 * style from @scribant/tokens; each has stories in Storybook, which are also its tests.
 */

export {
  accentFor,
  applyAppearance,
  chooseAccent,
  isAccent,
  MODES,
  resolveAppearance,
  schemeFor,
  type AppearanceChoice,
  type Density,
  type ThemeMode,
  type Resolved,
  type Scheme,
} from "./appearance/appearance.ts";
export { AppearanceSettings, type AppearanceSettingsProps } from "./appearance/AppearanceSettings.tsx";
export { AttachmentChip, AttachmentList, fileIcon, useFileSize, type AttachmentChipProps, type AttachmentListProps } from "./attachments/Attachments.tsx";
export { isImage, type Attached, type Attachment, type AttachmentActions, type AttachmentUpload } from "./attachments/types.ts";
export { Avatar, type AvatarProps } from "./avatar/Avatar.tsx";
export { initials } from "./avatar/initials.ts";
export { Badge, type BadgeProps, type BadgeTone } from "./badge/Badge.tsx";
export { Banner, type BannerProps, type BannerTone } from "./banner/Banner.tsx";
export { Button, type ButtonProps, type ButtonVariant } from "./button/Button.tsx";
export { ChannelDetailsSheet, type ChannelChanges, type ChannelDetailsSheetProps } from "./chat/ChannelDetails.tsx";
export { ChatComposer, type ChatComposerProps } from "./chat/ChatComposer.tsx";
export { CHAT_NAV_PANE, ChatLayout, ChatPlaceholder, ConversationPane, PostingBar, TypingLine, useChatNarrow, type ChatLayoutProps } from "./chat/ChatLayout.tsx";
export { ConversationHeader, type ConversationHeaderProps } from "./chat/ConversationHeader.tsx";
export { ConversationNav, type ConversationNavProps } from "./chat/ConversationNav.tsx";
export { EmojiPicker, type EmojiPickerProps } from "./chat/EmojiPicker.tsx";
export { ChatEnvironmentProvider, personColor, useChat, type ChatEnvironment, type Person } from "./chat/environment.tsx";
export { LinkPreviewCard, type LinkPreviewCardProps } from "./chat/LinkPreview.tsx";
export { MessageRow, type MessageRowProps } from "./chat/MessageRow.tsx";
export { MessageList, type MessageListProps } from "./chat/MessageList.tsx";
export { conversationName, conversationTitle } from "./chat/names.ts";
export { NewChannelSheet, type NewChannel, type NewChannelSheetProps, type NewSpace } from "./chat/NewChannel.tsx";
export { NewMessageSheet, type NewMessageSheetProps } from "./chat/NewMessage.tsx";
export { ThreadPane, type ThreadPaneProps } from "./chat/ThreadPane.tsx";
export { MailCompose, SUBJECT_MOST, type MailComposeHandle, type MailComposeProps } from "./mail/MailCompose.tsx";
export { MailLayout, MailPlaceholder, useMailNarrow, type MailLayoutProps } from "./mail/MailLayout.tsx";
export { DraftListPane, MailListPane, type DraftListPaneProps, type MailListPaneProps } from "./mail/MailListPane.tsx";
export { type MailListActions } from "./mail/MailListMenu.tsx";
export { mailboxName, MailNav, type MailNavProps } from "./mail/MailNav.tsx";
export {
  DeliveryNotes,
  GatewayBanner,
  MailHtml,
  QuarantineMark,
  quarantineReason,
  QuarantineReader,
  RemoteImages,
  type DeliveryNotesProps,
  type MailHtmlProps,
  type QuarantineReaderProps,
  type RemoteImagesProps,
} from "./gateway/Gateway.tsx";
export type { Arrival, CheckResult, Quarantined, QuarantineReason, SenderChecks } from "./gateway/types.ts";
export { MailDraftPreview, type MailDraftPreviewProps } from "./mail/MailDraftPreview.tsx";
export { MailReader, type MailReaderHandlers, type MailReaderProps, type ReplyProps } from "./mail/MailReader.tsx";
export { ConfirmDelete, type ConfirmDeleteProps } from "./mail/ConfirmDelete.tsx";
export { MailSettingsSheet, MOST_DELEGATES, type MailSettingsHandlers, type MailSettingsSheetProps, type MailSettingsTab } from "./mail/MailSettingsSheet.tsx";
export { droppable, folderKey, folderOf, samePlace } from "./mail/places.ts";
export { looksLikeAddress, MOST_RECIPIENTS, RecipientField, type RecipientFieldProps } from "./mail/RecipientField.tsx";
export {
  emptyMail,
  type Composed,
  type Mailbox,
  type MailAway,
  type MailClaim,
  type MailConversationData,
  type MailDecision,
  type MailDelivery,
  type MailDraft,
  type MailFiling,
  type MailFolder,
  type MailFromOutside,
  type MailItem,
  type MailListData,
  type MailNavigationData,
  type MailPlace,
  type MailReceipt,
  type MailRow,
  type MailRule,
  type MailSettingsData,
  type MailSignature,
  type MailTag,
  type MailTemplate,
  type MailTicket,
  type Recipient,
} from "./mail/types.ts";
export { priorityWords, ReplyKindSwitch, statusWords, TicketFields, TicketMarks, TicketStatusBadge, TicketViewPicker, useReplyPlaceholder, type ReplyKind, type TicketFieldsProps, type TicketIssueHandlers } from "./support/Ticket.tsx";
export { IssuePicker, type IssuePickerProps } from "./support/IssuePicker.tsx";
export { inTicketView, TICKET_PRIORITIES, TICKET_STATUSES, ticketOf, ticketPriority, ticketStatus, type LinkedIssue, type Ticket, type TicketPriority, type TicketStatus, type TicketView } from "./support/types.ts";
export type {
  ChatConversation,
  ChatDraft,
  ChatList,
  ChatMessage,
  ChatReaction,
  ChatSpace,
  MessageAbilities,
  MessageHandlers,
} from "./chat/types.ts";
export { DateField, DateTimeField, type DateFieldProps, type DateTimeFieldProps } from "./date-time-field/DateTimeField.tsx";
export { Checkbox, CheckboxGroup, type CheckboxGroupProps, type CheckboxProps } from "./checkbox/Checkbox.tsx";
export { ComboBox, type ComboBoxProps } from "./combo-box/ComboBox.tsx";
export { Composer, type ComposerHandle, type ComposerProps, type MentionCandidate } from "./composer/Composer.tsx";
export { linkAllowed, MAX_RICH_TEXT_CHARS, richTextExtensions, type MentionAttrs, type MentionKind } from "./composer/schema.ts";
export { hasWords, richTextChars, sendable } from "./composer/count.ts";
export { Dialog, DialogTrigger, Sheet, type Closable, type DialogProps, type SheetProps } from "./dialog/Dialog.tsx";
export type { ErrorMessage, FieldTextProps } from "./field/parts.tsx";
export { AppGlyph, type AppGlyphProps } from "./glyph/AppGlyph.tsx";
export { Localized } from "@fluent/react";
export { StringsProvider, useStrings, type StringsProviderProps, type Translate } from "./l10n/Strings.tsx";
export { uiResources } from "./l10n/resources.ts";
export {
  chooseLocales,
  makeBundles,
  mergeResources,
  msg,
  SOURCE_LOCALE,
  type Message,
  type MessageArgs,
  type Resources,
} from "./l10n/strings.ts";
export {
  PressMenuProvider,
  usePressMenu,
  useHasPressMenu,
  type PressMenu,
  type PressMenuDescription,
  type PressMenuItem,
  type PressMenuSystem,
  type PressRect,
  type PressStripItem,
  type StripEntry,
} from "./menu/PressMenu.tsx";
export { RowSwipeProvider, type RowSwipeSystem } from "./mail/swipe.tsx";
export { UndoSystemProvider, type UndoState, type UndoSystem } from "./docs/undo.tsx";
export { List, ListItem, type ListItemProps, type ListProps } from "./list/List.tsx";
export {
  ContextMenu,
  Menu,
  MenuItem,
  MenuSection,
  MenuSeparator,
  MenuTrigger,
  Submenu,
  type ContextMenuProps,
  type MenuItemProps,
  type MenuProps,
  type Point,
  type MenuSectionProps,
  type SubmenuProps,
} from "./menu/Menu.tsx";
export { formatShortcut, ShortcutError } from "./menu/shortcut.ts";
export { Option, type OptionProps } from "./option-list/OptionList.tsx";
export { Popover, type PopoverProps } from "./popover/Popover.tsx";
export { DocPage, FIELD as DOC_FIELD, newMirror, relativeSelection, useCompareEditor, useDocEditor, type CompareOptions, type DocEditorOptions } from "./docs/DocEditor.tsx";
export {
  CommentsPanel,
  CompareBar,
  DocFileMenu,
  DocHeader,
  DocLayout,
  DocToolbar,
  VersionsPanel,
  type CommentsPanelProps,
  type DocFileMenuHandlers,
  type DocHeaderProps,
  type DocLayoutProps,
  type DocToolbarProps,
  type VersionsPanelProps,
} from "./docs/Document.tsx";
export { TextFileEditor, TextFilePage, useTextFileEditor, type TextFileContent, type TextFileEditorProps, type TextFileFormat, type TextFilePageOptions, type TextFileState } from "./docs/TextFile.tsx";
export {
  DocsLayout,
  DocsNav,
  DocsNewMenu,
  FileColumns,
  FileDetail,
  FileFilters,
  FileIcons,
  FileListPane,
  FileStack,
  FileTable,
  FileViewer,
  filterItems,
  SavedPrompt,
  ShareSheet,
  sortItems,
  useDocsNarrow,
  useKindWords,
  type DocsNewHandlers,
  type FileColumn,
  type FileDetailHandlers,
  type FileFilter,
  type FilePreviewContent,
  type ViewedFile,
} from "./docs/Files.tsx";
export { MoveSheet, NAME_MOST as DOCS_NAME_MOST, NameSheet, TemplateSheet, type MoveSheetProps, type NameSheetProps, type TemplateChoice, type TemplateSheetProps } from "./docs/DocsSheets.tsx";
export { notesIn, removeComment, type SuggestionInText } from "./docs/suggest.ts";
export type {
  AccessEntry,
  CommentThread,
  CursorAt,
  DocAccess,
  DocPanel,
  DocPresence,
  DocsFolder,
  DocsItem,
  DocsPlace as DocsPlaceShown,
  DocsTreeItem,
  DocVersion,
  EditMode,
  FileVersion,
  FileView,
  ItemAccess,
  RemoteCursor,
  Role,
  Suggestion,
} from "./docs/types.ts";
export { IssueDetail, type IssueCommentShown, type IssueDetailHandlers, type IssueDetailProps, type IssueHistoryState } from "./issues/IssueDetail.tsx";
export {
  emptyWords as issuesEmptyWords,
  IssueBoard,
  IssueFilters,
  IssueListPane,
  IssueNav,
  IssuesEmpty,
  IssuesLayout,
  IssueTable,
  placeName as issuePlaceName,
  SeverityBadge,
  StatusBadge,
  type IssueLayoutKind,
} from "./issues/Issues.tsx";
export { IssueCommentBox, IssueListSheet, IssueSheet, type IssueFiles, type IssueListWritten, type IssueWritten, type MilestoneWritten } from "./issues/IssueSheets.tsx";
export { filterFor as issueFilter, historyEvents as issueHistoryEvents, placeKey as issuePlaceKey, placeOf as issuePlaceOf, type IssueEvent } from "./issues/places.ts";
export { isDone as isIssueDone, NO_FILTER as NO_ISSUE_FILTER, type IssueChange, type IssueFilterChoice, type IssueList, type IssuePlace, type IssueReports, type IssueReportShown, type IssueStatus, type IssueSummary, type Severity } from "./issues/types.ts";
export { ProgressBar, Spinner, type ProgressBarProps, type SpinnerProps } from "./progress/Progress.tsx";
export { Radio, RadioGroup, type RadioGroupProps, type RadioProps } from "./radio/RadioGroup.tsx";
export { greetingName, HomePage, partOfDay, type HomePageProps } from "./home/HomePage.tsx";
export type { HomeAppId, HomeConversation, HomeData, HomeDocument, HomeIssue, HomeItem, HomeMailItem, HomeOrg, HomeTicket } from "./home/types.ts";
export { SearchField, type SearchFieldProps } from "./search-field/SearchField.tsx";
export { SearchLayout, type SearchLayoutProps } from "./search/SearchLayout.tsx";
export { hitName, SearchResults, type SearchResultsProps } from "./search/SearchResults.tsx";
export { describeQuery, SAVED_SEARCH_NAME_MOST, SearchSidebar, type SearchSidebarProps } from "./search/SearchSidebar.tsx";
export { emptyQuery, filtered, isEmptyQuery, SEARCH_TYPES, type SavedSearch, type SearchHit, type SearchOrder, type SearchPlace, type SearchQuery, type SnippetSegment } from "./search/types.ts";
export { type Found } from "./chat/found.ts";
export { NotificationSettings, type NotificationLevel, type NotificationPreferences, type NotificationSettingsProps } from "./notifications/NotificationSettings.tsx";
export {
  DeviceList,
  DevicesSettings,
  EnterDetails,
  JoinOrg,
  JoinStart,
  OfferCode,
  OrgChoice,
  QrCode,
  scanWords,
  type Device as OwnDevice,
  type DeviceKind,
  type DeviceOffer,
  type DevicesOrg,
  type JoiningOrg,
} from "./devices/Devices.tsx";
export { TimeField, type TimeFieldProps } from "./time-field/TimeField.tsx";
export { QuickSwitcher, type QuickSwitcherProps, type SwitcherItem, type SwitcherKind } from "./switcher/QuickSwitcher.tsx";
export { SEARCH_ALL, switcherField, switcherRow, switcherRows, type SwitcherIcon, type SwitcherRow, type SwitcherRows, type SwitcherSection } from "./switcher/rows.ts";
export { SegmentedControl, type Segment, type SegmentedControlProps } from "./segmented/SegmentedControl.tsx";
export { Select, type SelectProps } from "./select/Select.tsx";
export { AppBar, type AppBarProps, type AskPanel } from "./shell/AppBar.tsx";
export { Column, useBeside, useColumn, useStacked, type ColumnInfo, type ColumnProps, type ColumnSystem } from "./shell/Column.tsx";
export {
  columnsThatFit,
  firstVisible,
  initialShell,
  MAX_COLUMNS,
  MIN_COLUMN_WIDTH,
  NARROW_COLUMN,
  shellReducer,
  type Mode,
  type ShellAction,
  type ShellState,
} from "./shell/model.ts";
export {
  UpdateSettings,
  type UpdateChannel,
  type UpdateSettingsProps,
  type UpdateStatus,
} from "./updates/UpdateSettings.tsx";
export { SettingsWindow, type SettingsSection, type SettingsWindowProps } from "./settings/SettingsWindow.tsx";
export { SettingsList, type SettingsListProps } from "./settings/SettingsList.tsx";
export { Shell, useShellState, type AppCreate, type AppItem, type AppLevel, type AppMenuItem, type AppLevels, type AppView, type ShellProps } from "./shell/Shell.tsx";
export { NO_TABS, systemTabs, type SystemChrome, type SystemLevel, type SystemStack, type SystemItem, type SystemItemId, type SystemMenuItem, type SystemShell, type SystemTab, type SystemTabs } from "./shell/system.ts";
export { orgColor } from "./shell/orgColor.ts";
export { OrgProgress, type OrgProgressProps } from "./shell/OrgProgress.tsx";
export { OrgSwitcher, OrgSwitcherPanel, type OrgSwitcherProps, type SwitcherOrg } from "./shell/OrgSwitcher.tsx";
export type { Device, ShellApp } from "./shell/types.ts";
export { Switch, type SwitchProps } from "./switch/Switch.tsx";
export {
  Table,
  TableBody,
  TableCell,
  TableColumn,
  TableHeader,
  TableRow,
  type TableBodyProps,
  type TableCellProps,
  type TableColumnProps,
  type TableHeaderProps,
  type TableProps,
  type TableRowProps,
} from "./table/Table.tsx";
export { Tab, TabList, TabPanel, Tabs, type TabListProps, type TabPanelProps, type TabProps, type TabsProps } from "./tabs/Tabs.tsx";
export { TextField, type TextFieldProps } from "./text-field/TextField.tsx";
export { Tooltip, type TooltipProps } from "./tooltip/Tooltip.tsx";
export { Tree, TreeItem, type TreeItemProps, type TreeProps } from "./tree/Tree.tsx";
