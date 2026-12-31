/** Who is signed in, on a server that has accounts. */
import { reactive } from "vue";
import { HttpError, routing, sessionApi, type PersonDto } from "./api";

export const session = reactive({
  /** The server asks people to sign in. */
  accounts: false,
  /** People can sign in through an identity provider. */
  provider: false,
  user: null as PersonDto | null,
  /** The session ended while the page was in use: the edits are still there. */
  expired: false,
  /** The server did not say whether it has accounts: nothing can be shown. */
  unreachable: false,
  /** Secret of the invitation link that opened the page. */
  invitation: "",
  error: "",
});

/** Reads what the link holds, then hides it: an address stays in the history. */
function readLink(): void {
  const given = new URLSearchParams(location.hash.slice(1));
  session.invitation = given.get("invite") ?? "";
  session.error = given.get("sign-in-error") ?? "";
  if (session.invitation || session.error) history.replaceState(null, "", location.pathname + location.search);
}

/** `true` when the projects can be loaded. */
export async function startSession(): Promise<boolean> {
  // The link was opened in a tab that already shows this page.
  window.addEventListener("hashchange", () => {
    if (location.hash.startsWith("#invite=")) location.reload();
  });
  let me: Awaited<ReturnType<typeof sessionApi.me>>;
  try {
    me = await sessionApi.me();
  } catch {
    session.unreachable = true;
    return false;
  }
  readLink();
  session.accounts = me.accounts;
  session.provider = me.provider ?? false;
  session.user = me.user ?? null;
  return !session.accounts || (session.user !== null && !session.invitation);
}

routing.user = () => session.user?.login ?? "";
routing.onSignedOut = () => {
  if (session.user) session.expired = true;
};

/** What the form must show: nothing when the page can be used. */
export const signInNeeded = (): boolean =>
  session.accounts && (session.user === null || session.expired || session.invitation !== "");

/** Someone just signed in: must the page load, go on as it is, or start again?
 * It goes on with its edits only for the person who made them. */
export function welcome(user: PersonDto): "load" | "go on" | "restart" {
  const next = !session.expired ? "load" : session.user?.login === user.login ? "go on" : "restart";
  session.user = user;
  session.expired = false;
  session.invitation = "";
  session.error = "";
  return next;
}

/** Back from the page of the identity provider, in another tab. */
export async function checkAgain(): Promise<PersonDto | null> {
  return (await sessionApi.me()).user ?? null;
}

export function message(err: unknown): string {
  if (err instanceof HttpError) return err.message.replace(/^HTTP \d+: /, "");
  return err instanceof Error ? err.message : String(err);
}
