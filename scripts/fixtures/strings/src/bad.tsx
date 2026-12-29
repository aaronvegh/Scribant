// The strings self-test's mistakes, each on the line the self-test names.
import { msg, useStrings } from "./strings";

export function Bad({ name }: { readonly name: string }) {
  const t = useStrings();
  return [
    t("missing-message"),
    t("greeting"),
    t("greeting", { name, surplus: 1 }),
    <div key="a">
      {t("farewell")}
      Hello there
      <button aria-label="Close" />
      <input placeholder="Type here" />
      {`Written in ${name}`}
    </div>,
  ];
}
const status = "Up to date";
const failure = "Something went wrong.";
