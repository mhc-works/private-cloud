import { Component, ElementRef, inject, signal, viewChild } from '@angular/core';
import { MatButton } from '@angular/material/button';

import { ErrorCode, type DeviceSession, type User } from '../api/generated/index.ts';
import type { Failure } from '../logic/failure.ts';
import { failureText, texts, timeText } from '../texts/texts.ts';
import { Confirmation } from './dialog.ts';
import { PageTitle } from './page-title.ts';
import { SessionData } from './session-data.ts';
import { Session } from './session.ts';

/** Who is signed in, on which devices, and the sign-out. */
@Component({
  selector: 'app-account',
  imports: [Confirmation, MatButton, PageTitle],
  template: `
    <h1 [appPageTitle]="texts.account">{{ user()?.name ?? texts.account }}</h1>
    @if (failure(); as failure) {
      <p class="failure" role="alert">{{ failureText(failure) }}</p>
      <button matButton="outlined" (click)="load()">{{ texts.tryAgain }}</button>
    } @else if (!devices()) {
      <p role="status">{{ texts.accountLoading }}</p>
    }
    @if (devices(); as devices) {
      <h2 #devicesHeading tabindex="-1">{{ texts.devices }}</h2>
      <ul>
        @for (device of devices; track device.id) {
          @let name = device.device_name ?? texts.deviceWithoutName;
          <li>
            <div>
              {{ device.is_current ? texts.currentDevice(name) : name }}
              <div class="last-used">{{ texts.lastUsed(timeText(device.last_used_at)) }}</div>
            </div>
            <!-- The button below the list signs out this device. -->
            @if (!device.is_current) {
              <button matButton="outlined" [attr.aria-label]="texts.signOutNamedDevice(name)" (click)="signOutDevice(device)">
                {{ texts.signOutDevice }}
              </button>
            }
          </li>
        }
      </ul>
    }
    <!-- Signing out deletes the Items from this browser. -->
    <button matButton (click)="askOrSignOut()">{{ texts.signOut }}</button>
    @if (unsentCount(); as count) {
      <app-confirmation [heading]="texts.signOut" [question]="texts.signOutQuestion(count)"
        [confirmation]="texts.signOutAnyway" (closed)="unsentCount.set(0)" (confirmed)="signOut()" />
    }
  `,
  styles: `
    ul { list-style: none; margin: 0 0 16px; padding: 0; }
    li { align-items: center; display: flex; gap: 16px; justify-content: space-between; max-width: 640px; padding-block: 8px; }
    li button { flex: none; }
    .last-used { font: var(--mat-sys-body-medium); }
  `,
})
export class Account {
  protected readonly texts = texts;
  protected readonly failureText = failureText;
  protected readonly timeText = timeText;
  private readonly session = inject(Session);
  private readonly data = inject(SessionData);
  /** While the page asks whether to sign out in spite of them. */
  protected readonly unsentCount = signal(0);
  protected readonly user = signal<User | undefined>(undefined);
  protected readonly devices = signal<DeviceSession[] | undefined>(undefined);
  protected readonly failure = signal<Failure | undefined>(undefined);
  private readonly devicesHeading = viewChild<ElementRef<HTMLElement>>('devicesHeading');

  constructor() {
    void this.load();
  }

  protected async askOrSignOut(): Promise<void> {
    this.unsentCount.set(await this.data.unsentCount());
    if (this.unsentCount() === 0) this.signOut();
  }

  protected signOut(): void {
    void this.session.signOut({ keepsItems: false });
  }

  protected async load(): Promise<void> {
    this.failure.set(undefined);
    const [user, devices] = await Promise.all([
      this.session.request((api) => api.getMe()),
      this.session.request((api) => api.listSessions()),
    ]);
    if (!user.ok) return this.failure.set(user.failure);
    if (!devices.ok) return this.failure.set(devices.failure);
    this.user.set(user.value);
    this.devices.set(devices.value);
  }

  protected async signOutDevice(device: DeviceSession): Promise<void> {
    const ended = await this.session.request((api) => api.endSession({ id: device.id }));
    // If the device is already signed out, the goal is reached.
    if (!ended.ok && !(ended.failure.kind === 'rejected' && ended.failure.code === ErrorCode.UnknownSession)) {
      return this.failure.set(ended.failure);
    }
    this.devicesHeading()?.nativeElement.focus(); // the button with the focus disappears
    await this.load();
  }
}
