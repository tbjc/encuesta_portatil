import { Injectable, signal } from '@angular/core';

import { ApiError, api } from './api';
import type { AuthUser, LoginResponse, Role } from './models';

@Injectable({ providedIn: 'root' })
export class AuthService {
  readonly user = signal<AuthUser | null>(null);

  private loaded = false;
  private pending: Promise<void> | null = null;

  hasRole(role: Role): boolean {
    return this.user()?.roles.includes(role) ?? false;
  }

  async ensureLoaded(): Promise<void> {
    if (this.loaded) {
      return;
    }
    this.pending ??= this.refresh().finally(() => {
      this.pending = null;
    });
    return this.pending;
  }

  async refresh(): Promise<void> {
    try {
      this.user.set(await api<AuthUser>('/auth/me'));
    } catch (error) {
      if (error instanceof ApiError && error.status === 401) {
        this.user.set(null);
      } else {
        throw error;
      }
    } finally {
      this.loaded = true;
    }
  }

  async login(username: string, password: string): Promise<AuthUser> {
    const response = await api<LoginResponse>('/auth/login', {
      method: 'POST',
      body: JSON.stringify({ username, password }),
    });
    this.user.set(response.user);
    this.loaded = true;
    return response.user;
  }

  async logout(): Promise<void> {
    try {
      await api<void>('/auth/logout', { method: 'POST' });
    } finally {
      this.user.set(null);
      this.loaded = true;
    }
  }

  async changePassword(currentPassword: string, newPassword: string): Promise<void> {
    await api('/auth/change-password', {
      method: 'POST',
      body: JSON.stringify({
        current_password: currentPassword,
        new_password: newPassword,
      }),
    });
    await this.refresh();
  }
}
