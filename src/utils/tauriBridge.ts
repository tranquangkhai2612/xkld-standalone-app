import { invoke } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';

export interface SchedulerStatus {
  interval_secs: number;
  paused: boolean;
}

export function isTauriRuntime(): boolean {
  return typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;
}

export async function finishCardAndSchedule(delaySecs?: number): Promise<void> {
  if (!isTauriRuntime()) return;
  await invoke('finish_card_and_schedule', { delaySecs: delaySecs ?? null });
}

export async function setSchedulerInterval(secs: number): Promise<void> {
  if (!isTauriRuntime()) return;
  await invoke('set_interval_secs', { secs });
}

export async function getSchedulerStatus(): Promise<SchedulerStatus | null> {
  if (!isTauriRuntime()) return null;
  return await invoke<SchedulerStatus>('get_scheduler_status');
}

export async function setSchedulerPaused(paused: boolean): Promise<void> {
  if (!isTauriRuntime()) return;
  await invoke('set_paused', { paused });
}

export async function onPopupTriggered(handler: () => void): Promise<UnlistenFn> {
  if (!isTauriRuntime()) return () => {};
  return await listen('popup-triggered', () => handler());
}

export async function onIntervalChanged(handler: (secs: number) => void): Promise<UnlistenFn> {
  if (!isTauriRuntime()) return () => {};
  return await listen<number>('interval-changed', (event) => handler(event.payload));
}

export async function onPauseChanged(handler: (paused: boolean) => void): Promise<UnlistenFn> {
  if (!isTauriRuntime()) return () => {};
  return await listen<boolean>('pause-changed', (event) => handler(event.payload));
}
