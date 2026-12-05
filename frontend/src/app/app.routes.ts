import { Routes } from '@angular/router';

import { sessionGuard, staffGuard } from './core/guards';
import { LoginPage } from './pages/login.page';
import { NoAccessPage } from './pages/no-access.page';
import { ResultsPage } from './pages/results.page';
import { SurveysPage } from './pages/surveys.page';

export const routes: Routes = [
  { path: 'login', component: LoginPage },
  {
    path: 'encuestas',
    component: SurveysPage,
    canActivate: [sessionGuard, staffGuard],
  },
  {
    path: 'encuestas/:id/resultados',
    component: ResultsPage,
    canActivate: [sessionGuard, staffGuard],
  },
  {
    path: 'sin-acceso',
    component: NoAccessPage,
    canActivate: [sessionGuard],
  },
  { path: '', pathMatch: 'full', redirectTo: 'encuestas' },
  { path: '**', redirectTo: 'encuestas' },
];
