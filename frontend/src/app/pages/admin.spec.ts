import { TestBed } from '@angular/core/testing';
import {
  ActivatedRoute,
  Router,
  convertToParamMap,
  provideRouter,
} from '@angular/router';
import { vi } from 'vitest';

import { AssignPage } from './assign.page';
import { SurveyFormPage } from './survey-form.page';
import type { PersonRef, SurveyDetail } from '../core/models';

const future = '2099-01-01T00:00:00.000Z';
const past = '2020-01-01T00:00:00.000Z';

function surveyDetail(overrides: Partial<SurveyDetail> = {}): SurveyDetail {
  return {
    id: 7,
    title: 'Encuesta publicada',
    description: null,
    status: 'published',
    start_at: past,
    end_at: future,
    created_at: past,
    updated_at: past,
    published_at: past,
    closed_at: null,
    created_by: { id: 1, username: 'admin', display_name: 'Admin' },
    current_version: {
      id: 70,
      version_number: 1,
      status: 'published',
      title: 'Encuesta publicada',
      description: null,
      published_at: past,
      created_at: past,
      questions: [],
    },
    draft_version: null,
    ...overrides,
  };
}

interface RecordedCall {
  url: string;
  init: RequestInit;
}

function jsonResponse(body: unknown, status = 200): Response {
  return new Response(JSON.stringify(body), {
    status,
    headers: { 'Content-Type': 'application/json', 'X-Total-Count': '1' },
  });
}

describe('SurveyFormPage', () => {
  afterEach(() => vi.unstubAllGlobals());

  it('saves the draft with its questions through the API', async () => {
    const calls: RecordedCall[] = [];
    vi.stubGlobal(
      'fetch',
      vi.fn((url: string, init: RequestInit = {}) => {
        calls.push({ url, init });
        return Promise.resolve(jsonResponse(surveyDetail({ status: 'draft' }), 201));
      }),
    );

    await TestBed.configureTestingModule({
      imports: [SurveyFormPage],
      providers: [
        provideRouter([]),
        {
          provide: ActivatedRoute,
          useValue: {
            snapshot: {
              paramMap: convertToParamMap({}),
              queryParamMap: convertToParamMap({}),
            },
          },
        },
      ],
    }).compileComponents();

    vi.spyOn(TestBed.inject(Router), 'navigate').mockResolvedValue(true);
    const fixture = TestBed.createComponent(SurveyFormPage);
    fixture.detectChanges();
    const page = fixture.componentInstance;
    page.title = 'Encuesta nueva';
    page.questions[0].prompt = '¿Cómo está?';
    await page.save();

    const post = calls.find((call) => call.init.method === 'POST');
    expect(post?.url).toBe('/api/surveys');
    const body = JSON.parse(String(post?.init.body));
    expect(body.title).toBe('Encuesta nueva');
    expect(body.questions).toHaveLength(1);
    expect(page.error()).toBeNull();
  });

  it('rejects a save without a title before calling the API', async () => {
    const fetchMock = vi.fn(() => Promise.resolve(jsonResponse({})));
    vi.stubGlobal('fetch', fetchMock);

    await TestBed.configureTestingModule({
      imports: [SurveyFormPage],
      providers: [
        provideRouter([]),
        {
          provide: ActivatedRoute,
          useValue: {
            snapshot: {
              paramMap: convertToParamMap({}),
              queryParamMap: convertToParamMap({}),
            },
          },
        },
      ],
    }).compileComponents();

    const fixture = TestBed.createComponent(SurveyFormPage);
    const page = fixture.componentInstance;
    page.title = '';
    await page.save();

    expect(page.error()).toContain('título');
    expect(fetchMock).not.toHaveBeenCalled();
  });
});

describe('AssignPage', () => {
  afterEach(() => vi.unstubAllGlobals());

  function configure(): void {
    TestBed.configureTestingModule({
      imports: [AssignPage],
      providers: [
        provideRouter([]),
        {
          provide: ActivatedRoute,
          useValue: { snapshot: { paramMap: convertToParamMap({ id: '7' }) } },
        },
      ],
    });
  }

  it('creates assignments only for the selected respondents', async () => {
    const person: PersonRef = { id: 5, username: 'ana', display_name: 'Ana' };
    const calls: RecordedCall[] = [];
    vi.stubGlobal(
      'fetch',
      vi.fn((url: string, init: RequestInit = {}) => {
        calls.push({ url, init });
        if (init.method === 'POST') {
          return Promise.resolve(jsonResponse([], 201));
        }
        if (url.startsWith('/api/surveys/7')) {
          return Promise.resolve(jsonResponse(surveyDetail()));
        }
        if (url.startsWith('/api/respondents')) {
          return Promise.resolve(jsonResponse([person]));
        }
        return Promise.resolve(jsonResponse([]));
      }),
    );

    configure();
    await TestBed.compileComponents();

    const fixture = TestBed.createComponent(AssignPage);
    const page = fixture.componentInstance;
    fixture.detectChanges();
    await vi.waitFor(() => expect(page.loading()).toBe(false));

    page.toggle(5, true);
    await page.create();

    const post = calls.find((call) => call.url === '/api/surveys/7/assignments');
    expect(post?.init.method).toBe('POST');
    expect(JSON.parse(String(post?.init.body))).toEqual({ respondent_ids: [5] });
    expect(page.selectedCount()).toBe(0);
  });

  it('registers a new respondent and marks it for assignment', async () => {
    const calls: RecordedCall[] = [];
    vi.stubGlobal(
      'fetch',
      vi.fn((url: string, init: RequestInit = {}) => {
        calls.push({ url, init });
        if (url === '/api/respondents' && init.method === 'POST') {
          return Promise.resolve(
            jsonResponse(
              {
                id: 9,
                username: 'nuevo',
                display_name: 'Nuevo respondedor',
                must_change_password: true,
              },
              201,
            ),
          );
        }
        if (url.startsWith('/api/surveys/7')) {
          return Promise.resolve(jsonResponse(surveyDetail()));
        }
        if (url.startsWith('/api/respondents')) {
          return Promise.resolve(
            jsonResponse([
              { id: 9, username: 'nuevo', display_name: 'Nuevo respondedor' },
            ]),
          );
        }
        return Promise.resolve(jsonResponse([]));
      }),
    );

    configure();
    await TestBed.compileComponents();

    const fixture = TestBed.createComponent(AssignPage);
    const page = fixture.componentInstance;
    fixture.detectChanges();
    await vi.waitFor(() => expect(page.loading()).toBe(false));

    page.newUsername = 'nuevo';
    page.newDisplayName = 'Nuevo respondedor';
    page.newPassword = 'secreto123';
    await page.createRespondent();

    const post = calls.find((call) => call.url === '/api/respondents');
    expect(post?.init.method).toBe('POST');
    expect(JSON.parse(String(post?.init.body))).toEqual({
      username: 'nuevo',
      display_name: 'Nuevo respondedor',
      password: 'secreto123',
    });
    expect(page.isSelected(9)).toBe(true);
    expect(page.newUsername).toBe('');
    expect(page.respondentNotice()).toContain('nuevo');
  });
});
