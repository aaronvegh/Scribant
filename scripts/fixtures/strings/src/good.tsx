// What the rules let through.
import { msg, useStrings } from "./strings";

/** A comment may say "Anything at all." */
export function Good({ name, open }: { readonly name: string; readonly open: boolean }) {
  const t = useStrings();
  const message = msg(open ? "greeting" : "greeting", { name });
  if (name === "") {
    throw new Error("A name is needed here.");
  }
  console.warn("Logged for developers.");
  return (
    <div className="cl-good cl-other" data-state="bottom start" aria-label={t("farewell")}>
      {t(message)}
      {name} (·)
      {/* strings: the product's name, the same in every language */}
      scribant
    </div>
  );
}
