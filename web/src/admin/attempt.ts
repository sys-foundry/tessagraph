/** One request at a time, and in words why the server refused it. */
import { reactive } from "vue";
import { message } from "../session";

export function attempts() {
  const state = reactive({ busy: false, why: "" });
  /** `true` when `work` went to its end. */
  async function attempt(work: () => Promise<void>): Promise<boolean> {
    if (state.busy) return false;
    state.busy = true;
    state.why = "";
    try {
      await work();
      return true;
    } catch (err) {
      state.why = message(err);
      return false;
    } finally {
      state.busy = false;
    }
  }
  return { state, attempt };
}

const DAY = new Intl.DateTimeFormat("en-GB", { dateStyle: "medium" });
const MOMENT = new Intl.DateTimeFormat("en-GB", { dateStyle: "medium", timeStyle: "medium" });
export const day = (at: number): string => DAY.format(at);
export const moment = (at: number): string => MOMENT.format(at);
