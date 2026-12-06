import { Routes } from '@angular/router';

import { respondentGuard, sessionGuard, staffGuard } from './core/guards';
import { AssignPage } from './pages/assign.page';
import { AssignmentPage } from './pages/assignment.page';
import { LoginPage } from './pages/login.page';
import { MyAssignmentsPage } from './pages/my-assignments.page';
import { NoAccessPage } from './pages/no-access.page';
import { ResultsPage } from './pages/results.page';
import { SurveyFormPage } from './pages/survey-form.page';
import { SurveysPage } from './pages/surveys.page';

export const routes: Routes = [
  { path: 'login', component: LoginPage },
  {
    path: 'encuestas',
    component: SurveysPage,
    canActivate: [sessionGuard, staffGuard],
  },
  {
    path: 'encuestas/nueva',
    component: SurveyFormPage,
    canActivate: [sessionGuard, staffGuard],
  },
  {
    path: 'encuestas/:id/editar',
    component: SurveyFormPage,
    canActivate: [sessionGuard, staffGuard],
  },
  {
    path: 'encuestas/:id/asignar',
    component: AssignPage,
    canActivate: [sessionGuard, staffGuard],
  },
  {
    path: 'encuestas/:id/resultados',
    component: ResultsPage,
    canActivate: [sessionGuard, staffGuard],
  },
  {
    path: 'mis-encuestas',
    component: MyAssignmentsPage,
    canActivate: [sessionGuard, respondentGuard],
  },
  {
    path: 'mis-encuestas/:id',
    component: AssignmentPage,
    canActivate: [sessionGuard, respondentGuard],
  },
  {
    path: 'sin-acceso',
    component: NoAccessPage,
    canActivate: [sessionGuard],
  },
  { path: '', pathMatch: 'full', redirectTo: 'encuestas' },
  { path: '**', redirectTo: 'encuestas' },
];
