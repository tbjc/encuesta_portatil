import { inject } from '@angular/core';
import { Router, type CanActivateFn } from '@angular/router';

import { AuthService } from './auth.service';
import type { AuthUser, Role } from './models';

export function homePath(user: AuthUser): string {
  if (isStaff(user)) {
    return '/encuestas';
  }
  return user.roles.includes('respondent') ? '/mis-encuestas' : '/sin-acceso';
}

export function isStaff(user: AuthUser): boolean {
  return user.roles.includes('administrator') || user.roles.includes('registrar');
}

export function roleLabel(roles: Role[]): string {
  if (roles.includes('administrator')) {
    return 'Administrador';
  }
  if (roles.includes('registrar')) {
    return 'Registrador';
  }
  return 'Respondedor';
}

export const sessionGuard: CanActivateFn = async () => {
  const auth = inject(AuthService);
  const router = inject(Router);

  try {
    await auth.ensureLoaded();
  } catch {
    return router.createUrlTree(['/login']);
  }

  const user = auth.user();
  if (!user || user.must_change_password) {
    return router.createUrlTree(['/login']);
  }
  return true;
};

export const staffGuard: CanActivateFn = () => {
  const auth = inject(AuthService);
  const router = inject(Router);
  const user = auth.user();

  if (!user) {
    return router.createUrlTree(['/login']);
  }
  if (!isStaff(user)) {
    return router.createUrlTree([homePath(user)]);
  }
  return true;
};

export const respondentGuard: CanActivateFn = () => {
  const auth = inject(AuthService);
  const router = inject(Router);
  const user = auth.user();

  if (!user) {
    return router.createUrlTree(['/login']);
  }
  if (!user.roles.includes('respondent')) {
    return router.createUrlTree([homePath(user)]);
  }
  return true;
};
