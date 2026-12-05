import {
  Component,
  ElementRef,
  afterNextRender,
  inject,
  signal,
  viewChild,
} from '@angular/core';
import { FormsModule } from '@angular/forms';
import { Router } from '@angular/router';

import { ApiError } from '../core/api';
import { AuthService } from '../core/auth.service';
import { homePath } from '../core/guards';

type Mode = 'login' | 'change';

@Component({
  selector: 'app-login',
  imports: [FormsModule],
  templateUrl: './login.page.html',
})
export class LoginPage {
  private readonly auth = inject(AuthService);
  private readonly router = inject(Router);
  private readonly firstField = viewChild<ElementRef<HTMLInputElement>>('firstField');

  readonly checking = signal(true);
  readonly mode = signal<Mode>('login');
  readonly busy = signal(false);
  readonly error = signal<string | null>(null);

  readonly username = signal('');
  readonly password = signal('');
  readonly currentPassword = signal('');
  readonly newPassword = signal('');
  readonly confirmPassword = signal('');

  constructor() {
    afterNextRender(() => {
      void this.start();
    });
  }

  async onLogin(): Promise<void> {
    if (this.busy()) {
      return;
    }
    this.error.set(null);
    this.busy.set(true);
    try {
      const user = await this.auth.login(this.username().trim(), this.password());
      this.password.set('');
      if (user.must_change_password) {
        this.mode.set('change');
        this.focusFirstField();
        return;
      }
      await this.router.navigateByUrl(homePath(user));
    } catch (error) {
      this.error.set(messageOf(error));
    } finally {
      this.busy.set(false);
    }
  }

  async onChangePassword(): Promise<void> {
    if (this.busy()) {
      return;
    }
    this.error.set(null);

    const newPassword = this.newPassword();
    if (newPassword.length < 8) {
      this.error.set('La contraseña nueva debe tener al menos 8 caracteres.');
      return;
    }
    if (newPassword.length > 128) {
      this.error.set('La contraseña nueva no puede superar 128 caracteres.');
      return;
    }
    if (newPassword !== this.confirmPassword()) {
      this.error.set('La confirmación no coincide con la contraseña nueva.');
      return;
    }

    this.busy.set(true);
    try {
      await this.auth.changePassword(this.currentPassword(), newPassword);
      this.currentPassword.set('');
      this.newPassword.set('');
      this.confirmPassword.set('');
      const user = this.auth.user();
      await this.router.navigateByUrl(user ? homePath(user) : '/login');
    } catch (error) {
      this.error.set(messageOf(error));
    } finally {
      this.busy.set(false);
    }
  }

  private async start(): Promise<void> {
    try {
      await this.auth.ensureLoaded();
      const user = this.auth.user();
      if (!user) {
        return;
      }
      if (user.must_change_password) {
        this.mode.set('change');
        this.focusFirstField();
      } else {
        await this.router.navigateByUrl(homePath(user));
      }
    } catch {
      this.error.set('No se pudo comprobar la sesión. Intente iniciar sesión.');
    } finally {
      this.checking.set(false);
    }
  }

  private focusFirstField(): void {
    setTimeout(() => this.firstField()?.nativeElement.focus());
  }
}

function messageOf(error: unknown): string {
  return error instanceof ApiError
    ? error.message
    : 'No se pudo completar la operación.';
}
