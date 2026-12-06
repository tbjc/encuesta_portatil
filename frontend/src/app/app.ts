import {
  Component,
  ElementRef,
  afterNextRender,
  inject,
  viewChild,
} from '@angular/core';
import {
  NavigationEnd,
  Router,
  RouterLink,
  RouterLinkActive,
  RouterOutlet,
} from '@angular/router';
import { filter } from 'rxjs';

import { AuthService } from './core/auth.service';
import { homePath, isStaff, roleLabel } from './core/guards';

@Component({
  selector: 'app-root',
  imports: [RouterLink, RouterLinkActive, RouterOutlet],
  templateUrl: './app.html',
})
export class App {
  readonly auth = inject(AuthService);
  readonly roleLabel = roleLabel;
  readonly homePath = homePath;
  readonly isStaff = isStaff;

  private readonly router = inject(Router);
  private readonly main = viewChild<ElementRef<HTMLElement>>('contenido');

  constructor() {
    this.router.events
      .pipe(filter((event) => event instanceof NavigationEnd))
      .subscribe(() => {
        this.main()?.nativeElement.focus();
      });

    afterNextRender(() => {
      this.main()?.nativeElement.focus();
    });
  }

  async logout(): Promise<void> {
    await this.auth.logout();
    await this.router.navigate(['/login']);
  }
}
