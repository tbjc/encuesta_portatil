import { Component, inject } from '@angular/core';
import { Router } from '@angular/router';

import { AuthService } from '../core/auth.service';

@Component({
  selector: 'app-no-access',
  template: `
    <section class="auth-card" aria-labelledby="no-access-title">
      <h1 id="no-access-title">Acceso restringido</h1>
      <p>
        Su cuenta no tiene acceso a los paneles de administración. El
        cuestionario para respondedores todavía no está disponible en esta
        interfaz.
      </p>
      <button class="button" type="button" (click)="logout()">
        Cerrar sesión
      </button>
    </section>
  `,
})
export class NoAccessPage {
  private readonly auth = inject(AuthService);
  private readonly router = inject(Router);

  async logout(): Promise<void> {
    await this.auth.logout();
    await this.router.navigate(['/login']);
  }
}
