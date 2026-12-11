/**
 * The bridge to the Rust side: every request goes to the single `ipc` command, which checks
 * which page may send it; events come as Tauri events. Both are typed by the bindings that
 * the Rust types generate (`cargo test` writes them to ./bindings).
 */
import type { DeviceCode } from './bindings/DeviceCode';
import type { DiscordChannels } from './bindings/DiscordChannels';
import type { DiscordState } from './bindings/DiscordState';
import type { EmoteList } from './bindings/EmoteList';
import type { Event } from './bindings/Event';
import type { Init } from './bindings/Init';
import type { Message } from './bindings/Message';
import type { Request } from './bindings/Request';
import type { Settings } from './bindings/Settings';
import type { SettingsSaved } from './bindings/SettingsSaved';

interface Tauri {
  core: { invoke: (cmd: string, args: unknown) => Promise<unknown> };
  event: { listen: (name: string, fn: (e: { payload: unknown }) => void) => Promise<() => void> };
}
const tauri = (window as unknown as { __TAURI__: Tauri }).__TAURI__;

/** What each request answers with (null where it answers nothing). Failures reject. */
interface Answers {
  'app:init': Init;
  'chat:history': Message[];
  'reply:get-emotes': EmoteList;
  'reply:favorite': string[];
  'discord:set-token': DiscordState;
  'discord:remove': DiscordState;
  'discord:channels': DiscordChannels;
  'youtube:detect': string;
  'settings:update': SettingsSaved;
  'theme:import': Settings;
  'auth:start': DeviceCode;
  'diagnostics:get': string;
}

type Channel = Request['channel'];
type PayloadOf<C extends Channel> = Extract<Request, { channel: C }> extends { payload: infer P } ? [payload: P] : [];
type AnswerOf<C extends Channel> = C extends keyof Answers ? Answers[C] : null;

export type DeepPartial<T> = T extends readonly unknown[] ? T : T extends object ? { [K in keyof T]?: DeepPartial<T[K]> } : T;

export async function invoke<C extends Channel>(channel: C, ...payload: PayloadOf<C>): Promise<AnswerOf<C>> {
  return (await tauri.core.invoke('ipc', { request: { channel, payload: payload[0] ?? null } })) as AnswerOf<C>;
}

/** Fire and forget: a failure is only logged. */
export function send<C extends Channel>(channel: C, ...payload: PayloadOf<C>): void {
  invoke(channel, ...payload).catch((e: unknown) => {
    console.warn(channel, e);
  });
}

export const saveSettings = (patch: DeepPartial<Settings>): Promise<SettingsSaved> => invoke('settings:update', patch);

type EventName = Event['event'];
type EventPayload<E extends EventName> = Extract<Event, { event: E }> extends { payload: infer P } ? P : null;

const registering: Promise<void>[] = [];

export function on<E extends EventName>(name: E, fn: (payload: EventPayload<E>) => void): void {
  registering.push(
    tauri.event.listen(name, (e) => {
      fn(e.payload as EventPayload<E>);
    }).then(() => undefined),
  );
}

/** Resolves once every `on` so far really receives events (registering takes a moment). */
export async function listening(): Promise<void> {
  await Promise.all(registering.splice(0));
}
