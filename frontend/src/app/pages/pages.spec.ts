import { TestBed } from '@angular/core/testing';
import {
  ActivatedRoute,
  convertToParamMap,
  provideRouter,
} from '@angular/router';
import { vi } from 'vitest';

import { ResultsPage } from './results.page';
import { SurveysPage } from './surveys.page';
import type { ResultsResponse, SurveySummary } from '../core/models';

const survey: SurveySummary = {
  id: 7,
  title: 'Encuesta cerrada',
  status: 'closed',
  start_at: '2026-01-01T00:00:00.000Z',
  end_at: '2026-01-02T00:00:00.000Z',
  created_at: '2026-01-01T00:00:00.000Z',
  updated_at: '2026-01-02T00:00:00.000Z',
  created_by: { id: 1, username: 'admin', display_name: 'Admin' },
  current_version_number: 1,
  has_draft: false,
};

const results: ResultsResponse = {
  survey: {
    id: 7,
    title: 'Encuesta cerrada',
    description: null,
    status: 'closed',
    start_at: survey.start_at,
    end_at: survey.end_at,
    closed_at: '2026-01-02T00:00:00.000Z',
  },
  server_time: '2026-01-03T00:00:00.000Z',
  scope: 'assigned_by_registrar',
  counts: { total: 1, completed: 1, expired: 0, unanswered: 0 },
  versions: [
    {
      id: 70,
      version_number: 1,
      title: 'Encuesta cerrada',
      published_at: '2026-01-01T00:00:00.000Z',
      questions: [
        {
          id: 71,
          position: 1,
          kind: 'single_choice',
          prompt: '¿Acepta?',
          help_text: null,
          is_required: true,
          answered: 1,
          options: [
            { id: 72, position: 1, label: 'Sí', count: 1 },
            { id: 73, position: 2, label: 'No', count: 0 },
          ],
        },
      ],
    },
  ],
  attempts: [
    {
      id: 74,
      attempt_number: 1,
      version_id: 70,
      version_number: 1,
      respondent: { id: 5, username: 'ana', display_name: 'Ana' },
      assigned_by: { id: 2, username: 'reg', display_name: 'Registrador' },
      status: 'completed',
      report_status: 'completed',
      assigned_at: '2026-01-01T00:00:00.000Z',
      started_at: '2026-01-01T00:00:00.000Z',
      completed_at: '2026-01-01T01:00:00.000Z',
      expired_at: null,
      submitted_at: '2026-01-01T01:00:00.000Z',
      answers: [
        {
          question_id: 71,
          value_text: null,
          option_ids: [72],
          saved_at: '2026-01-01T01:00:00.000Z',
        },
      ],
    },
  ],
};

function stubFetch(body: unknown, headers: Record<string, string> = {}): void {
  vi.stubGlobal(
    'fetch',
    vi.fn().mockImplementation(() =>
      Promise.resolve(
        new Response(JSON.stringify(body), {
          status: 200,
          headers: { 'Content-Type': 'application/json', ...headers },
        }),
      ),
    ),
  );
}

describe('SurveysPage', () => {
  afterEach(() => vi.unstubAllGlobals());

  it('renders a finished survey with a link to its results', async () => {
    stubFetch([survey], { 'X-Total-Count': '1' });
    await TestBed.configureTestingModule({
      imports: [SurveysPage],
      providers: [provideRouter([])],
    }).compileComponents();

    const fixture = TestBed.createComponent(SurveysPage);
    fixture.detectChanges();
    await vi.waitFor(() => expect(fixture.componentInstance.loading()).toBe(false));
    fixture.detectChanges();

    const element = fixture.nativeElement as HTMLElement;
    expect(element.textContent).toContain('Encuesta cerrada');
    expect(element.textContent).toContain('Ver resultados');
    expect(element.querySelector('a[href="/encuestas/7/resultados"]')).toBeTruthy();
  });
});

describe('ResultsPage', () => {
  afterEach(() => vi.unstubAllGlobals());

  it('shows the distribution, the attempt and the download link', async () => {
    stubFetch(results);
    await TestBed.configureTestingModule({
      imports: [ResultsPage],
      providers: [
        provideRouter([]),
        {
          provide: ActivatedRoute,
          useValue: { snapshot: { paramMap: convertToParamMap({ id: '7' }) } },
        },
      ],
    }).compileComponents();

    const fixture = TestBed.createComponent(ResultsPage);
    fixture.detectChanges();
    await vi.waitFor(() => expect(fixture.componentInstance.loading()).toBe(false));
    fixture.detectChanges();

    const element = fixture.nativeElement as HTMLElement;
    expect(element.textContent).toContain('Solo los intentos que usted asignó');
    expect(element.textContent).toContain('Ana');
    expect(element.textContent).toContain('Sí');
    expect(element.querySelector('a[href="/api/surveys/7/report.xlsx"]')).toBeTruthy();
  });
});
