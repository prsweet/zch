tell application "System Events" to set frontAppName to name of first application process whose frontmost is true
tell application "__APP__"
    if (count of windows) is 0 then make new document with properties {URL:"about:blank"}
    tell window 1 to set submitTab to make new tab with properties {URL:"__SUBMIT_URL__#__TAG__"}
    try
        do JavaScript "window.name = '__TAG__';" in submitTab
    end try
    set tabLostPolls to 0
    set blockedPolls to 0
    set captchaAlerted to false
    repeat 120 times
        delay 2
        set foundTab to my findSubmitTab(submitTab, "__TAG__", "__CF_HOST__")
        if foundTab is missing value then
            set tabLostPolls to tabLostPolls + 1
            if tabLostPolls is greater than 9 then return "INTERRUPTED: __APP__ tab was closed"
        else
            set tabLostPolls to 0
            set submitTab to foundTab
            try
                set pageCheck to do JavaScript "(function(){
                    var isC = false;
                    if(document.title.indexOf('Just a moment')>-1 || document.title.indexOf('Attention Required')>-1) isC=true;
                    if(isC) return 'CAPTCHA';
                    if(document.querySelector('__READY_SELECTOR__')) return 'READY';
                    var t=((document.title||'')+' '+(document.body?document.body.textContent.slice(0,200):'')).toLowerCase();
                    if(document.readyState==='complete' && t.indexOf('403')>-1 && t.indexOf('forbidden')>-1) return 'BLOCKED';
                    return 'WAITING';
                })()" in submitTab
                if pageCheck is "READY" then exit repeat
                if pageCheck is "BLOCKED" then
                    set blockedPolls to blockedPolls + 1
                    if blockedPolls is greater than 2 then return "BLOCKED: Codeforces answered 403 Forbidden; nothing was submitted"
                else
                    set blockedPolls to 0
                end if
                if pageCheck is "CAPTCHA" then
                    if captchaAlerted is false then
                        set captchaAlerted to true
                        my alertCaptcha(submitTab, "__TAG__", "__CF_HOST__")
                    end if
                end if
            on error errMsg
                if errMsg contains "not allowed" then return "ERROR: Enable 'Allow JavaScript from Apple Events' in __APP__"
            end try
        end if
    end repeat
    delay 0.5
    set foundTab to my findSubmitTab(submitTab, "__TAG__", "__CF_HOST__")
    if foundTab is missing value then return "INTERRUPTED: __APP__ tab was closed"
    set submitTab to foundTab
    set baselineJS to read POSIX file "__BASELINE_JS_PATH__"
    set baseId to "0"
    set problemName to ""
    set baselineRaw to ""
    try
        set baselineRaw to (do JavaScript baselineJS in submitTab) as text
    end try
    if baselineRaw is not "" then
        set baseBar to offset of "|" in baselineRaw
        if baseBar is 0 then
            set baseId to baselineRaw
        else
            if baseBar > 1 then set baseId to text 1 thru (baseBar - 1) of baselineRaw
            if baseBar < (length of baselineRaw) then set problemName to text (baseBar + 1) thru -1 of baselineRaw
        end if
    end if
    set fillJS to read POSIX file "__FILL_JS_PATH__"
    set fillOK to false
    repeat 3 times
        set foundTab to my findSubmitTab(submitTab, "__TAG__", "__CF_HOST__")
        if foundTab is missing value then
            delay 2
        else
            set submitTab to foundTab
            my stampWindowName(submitTab, "__TAG__", "__CF_HOST__")
            try
                set submitResult to do JavaScript fillJS in submitTab
                set fillOK to true
                exit repeat
            on error errMsg
                if errMsg contains "not allowed" then return "ERROR: Enable 'Allow JavaScript from Apple Events' in __APP__"
                delay 2
            end try
        end if
    end repeat
    if fillOK is false then return "INTERRUPTED: __APP__ tab was closed"
    if submitResult does not start with "SUBMITTED" then return submitResult
    set notFoundElapsed to 0
    set notFoundLimit to 40
    set lastPollTime to (current date)
    delay 4
    repeat 3 times
        set foundTab to my findSubmitTab(submitTab, "__TAG__", "__CF_HOST__")
        if foundTab is missing value then
            set tabLostPolls to tabLostPolls + 1
            if tabLostPolls is greater than 9 then return "INTERRUPTED: __APP__ tab was closed"
        else
            set tabLostPolls to 0
            set submitTab to foundTab
            set curURL to ""
            try
                set curURL to URL of submitTab
            end try
            if curURL contains "__RESULTS_MARK__" then exit repeat
            set pageMark to ""
            try
                set pageMark to do JavaScript "(function(){ if (document.readyState !== 'complete') return 'PENDING'; var t = document.title || ''; if (t.indexOf('Just a moment') > -1 || t.indexOf('Attention Required') > -1) return 'CHECK'; var errs = document.querySelectorAll('.error, .alert-danger'); for (var i = 0; i < errs.length; i++) { var el = errs[i]; if (!el.hidden && (!el.style || (el.style.display !== 'none' && el.style.visibility !== 'hidden')) && (el.textContent || '').trim() !== '') return 'CHECK'; } if (document.querySelector('.cf-turnstile, #turnstile-wrapper, .g-recaptcha, iframe[src*=\"captcha\"], iframe[src*=\"challenge\"], iframe[src*=\"turnstile\"]')) return 'CHECK'; return document.querySelector('.alert-success') ? 'DONE' : 'QUIET'; })()" in submitTab
            end try
            if pageMark is "CHECK" then exit repeat
            if pageMark is "DONE" then
                set URL of submitTab to "__RESULTS_URL__"
                delay 2
                exit repeat
            end if
        end if
        delay 2
    end repeat
    log "submitted · waiting for the verdict"
    set resultJS to read POSIX file "__RESULT_JS_PATH__"
    set subId to ""
    set resultInfo to "UNKNOWN: Timed out"
    set resCaptchaAlerted to false
    set blockedPolls to 0
    repeat 120 times
        set nowTime to (current date)
        set stepSeconds to nowTime - lastPollTime
        if stepSeconds < 0 then set stepSeconds to 0
        set lastPollTime to nowTime
        set foundTab to my findSubmitTab(submitTab, "__TAG__", "__CF_HOST__")
        if foundTab is missing value then
            set tabLostPolls to tabLostPolls + 1
            if tabLostPolls is greater than 9 then return "INTERRUPTED: __APP__ tab was closed"
            delay 2
        else
            set tabLostPolls to 0
            set submitTab to foundTab
            set rawInfo to "|WAIT"
            try
                set rawInfo to (do JavaScript ("var ZCH_ID='" & subId & "'; var ZCH_BASE='" & baseId & "'; var ZCH_NAME='" & problemName & "';" & resultJS) in submitTab) as text
            end try
            -- The script answers "<submission id>|<state>"; keep the id.
            set barPos to offset of "|" in rawInfo
            if barPos is 0 then
                set resultInfo to rawInfo
            else
                if barPos > 1 then set subId to text 1 thru (barPos - 1) of rawInfo
                if barPos < (length of rawInfo) then
                    set resultInfo to text (barPos + 1) thru -1 of rawInfo
                else
                    set resultInfo to "WAIT"
                end if
            end if

            if resultInfo is "CAPTCHA" or resultInfo is "CAPTCHA_FETCH" then
                set notFoundElapsed to 0
                if resCaptchaAlerted is false then
                    set resCaptchaAlerted to true
                    my alertCaptcha(submitTab, "__TAG__", "__CF_HOST__")
                    -- The challenge came from the background fetch: show it in the tab.
                    if resultInfo is "CAPTCHA_FETCH" then set URL of submitTab to "__RESULTS_URL__"
                end if
                log "CAPTCHA: Waiting for you to solve it..."
            else
                log resultInfo
                set resCaptchaAlerted to false
                if subId is "" and resultInfo does not start with "RESULT:" and resultInfo does not start with "REJECTED:" and resultInfo does not start with "BLOCKED:" then
                    set notFoundElapsed to notFoundElapsed + stepSeconds
                    if notFoundElapsed is greater than or equal to notFoundLimit then
                        set resultInfo to "NOT FOUND: it may not have been submitted; check My submissions"
                        exit repeat
                    end if
                end if
            end if

            if resultInfo starts with "RESULT:" or resultInfo starts with "REJECTED:" then exit repeat
            if resultInfo starts with "BLOCKED:" then
                set blockedPolls to blockedPolls + 1
                if blockedPolls is greater than 4 then
                    set resultInfo to "BLOCKED: Codeforces answered " & (text 10 thru -1 of resultInfo) & "; check the verdict on the site"
                    exit repeat
                end if
            else
                set blockedPolls to 0
            end if
            delay 2
        end if
    end repeat
    if resultInfo starts with "BLOCKED:" or resultInfo starts with "NOT FOUND:" then
        -- Leave the tab open: the verdict may be there, or the user can check or submit.
    else
        if resultInfo does not start with "RESULT:" and resultInfo does not start with "REJECTED:" then
            set resultInfo to "TIMED OUT: the judge did not answer (last state: " & resultInfo & ")"
        end if
        set tabToClose to my findSubmitTab(submitTab, "__TAG__", "__CF_HOST__")
        if tabToClose is not missing value then
            try
                close tabToClose
            end try
        end if
    end if
end tell
try
    tell application frontAppName to activate
end try
return resultInfo

on isCodeforcesURL(theURL, cfHost)
    set httpsOrigin to "https://" & cfHost
    set httpOrigin to "http://" & cfHost
    if theURL is httpsOrigin or theURL starts with (httpsOrigin & "/") then return true
    if theURL is httpOrigin or theURL starts with (httpOrigin & "/") then return true
    return false
end isCodeforcesURL

on readWindowName(theTab, cfHost)
    tell application "__APP__"
        set u to ""
        try
            set u to URL of theTab
        end try
        if my isCodeforcesURL(u, cfHost) then
            set tabName to ""
            try
                set tabName to (do JavaScript "window.name" in theTab) as text
            end try
            return tabName
        end if
    end tell
    return ""
end readWindowName

on stampWindowName(theTab, wantedTag, cfHost)
    tell application "__APP__"
        set u to ""
        try
            set u to URL of theTab
        end try
        if my isCodeforcesURL(u, cfHost) then
            try
                do JavaScript ("if (window.name !== '" & wantedTag & "') window.name = '" & wantedTag & "';") in theTab
            end try
        end if
    end tell
end stampWindowName

on findSubmitTab(theTab, wantedTag, cfHost)
    tell application "__APP__"
        set u to ""
        try
            set u to URL of theTab
        end try
        if u contains ("#" & wantedTag) then
            my stampWindowName(theTab, wantedTag, cfHost)
            return theTab
        end if
        repeat with w in windows
            try
                repeat with t in tabs of w
                    set tu to ""
                    try
                        set tu to URL of t
                    end try
                    if tu contains ("#" & wantedTag) then
                        my stampWindowName(t, wantedTag, cfHost)
                        return t
                    end if
                end repeat
            end try
        end repeat
        if (my readWindowName(theTab, cfHost)) is wantedTag then return theTab
        repeat with w in windows
            try
                repeat with t in tabs of w
                    if (my readWindowName(t, cfHost)) is wantedTag then return t
                end repeat
            end try
        end repeat
    end tell
    return missing value
end findSubmitTab

on alertCaptcha(theTab, wantedTag, cfHost)
    tell application "__APP__"
        try
            set targetURL to URL of theTab
            set targetIndex to index of theTab
            repeat with w in windows
                try
                    repeat with t in tabs of w
                        try
                            set tu to URL of t
                            if tu is targetURL and (index of t) is targetIndex then
                                if tu contains ("#" & wantedTag) or (my readWindowName(t, cfHost)) is wantedTag then
                                    set current tab of w to t
                                    try
                                        set index of w to 1
                                    end try
                                    exit repeat
                                end if
                            end if
                        end try
                    end repeat
                end try
            end repeat
        end try
        activate
    end tell
    try
        display notification "Solve the CAPTCHA to continue this submission." with title "__APP__ CAPTCHA" sound name "Ping"
    end try
    log "CAPTCHA: Please solve the CAPTCHA in __APP__..."
end alertCaptcha
